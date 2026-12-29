use std::rc::Rc;

use super::order::Frame;
use crate::extraction::office::drawing::TextStyle;
use crate::extraction::office::xml::{Element, Tree};

#[derive(Clone, Copy)]
pub(super) struct Shift {
    scale: (f64, f64),
    by: (f64, f64),
}

impl Shift {
    pub(super) const NONE: Self = Self {
        scale: (1.0, 1.0),
        by: (0.0, 0.0),
    };

    pub(super) fn inside(self, group: Element<'_>) -> Self {
        let Some(place) = group.down(&["p:grpSpPr", "a:xfrm"]) else {
            return self;
        };
        let at = |name: &str, x: &str, y: &str| {
            let node = place.child(name)?;
            Some((number(node, x)?, number(node, y)?))
        };
        let (Some(to), Some(size), Some(from), Some(inner)) = (
            at("a:off", "x", "y"),
            at("a:ext", "cx", "cy"),
            at("a:chOff", "x", "y"),
            at("a:chExt", "cx", "cy"),
        ) else {
            return self;
        };
        let ratio = |size: f64, inner: f64| if inner > 0.0 { size / inner } else { 1.0 };
        let scale = (ratio(size.0, inner.0), ratio(size.1, inner.1));
        let by = (to.0 - from.0 * scale.0, to.1 - from.1 * scale.1);
        Self {
            scale: (self.scale.0 * scale.0, self.scale.1 * scale.1),
            by: (
                self.by.0 + by.0 * self.scale.0,
                self.by.1 + by.1 * self.scale.1,
            ),
        }
    }

    fn place(self, frame: Frame) -> Frame {
        let x = |x: f64| x * self.scale.0 + self.by.0;
        let y = |y: f64| y * self.scale.1 + self.by.1;
        Frame {
            left: x(frame.left),
            top: y(frame.top),
            right: x(frame.right),
            bottom: y(frame.bottom),
        }
    }
}

fn number(node: Element<'_>, name: &str) -> Option<f64> {
    node.attr(name)?.parse().ok()
}

pub(super) fn frame_of(shape: Element<'_>, shift: Shift) -> Option<Frame> {
    let place = shape
        .child("p:xfrm")
        .or_else(|| shape.down(&["p:spPr", "a:xfrm"]))
        .or_else(|| shape.down(&["p:grpSpPr", "a:xfrm"]))?;
    let (from, size) = (place.child("a:off")?, place.child("a:ext")?);
    let (left, top) = (number(from, "x")?, number(from, "y")?);
    Some(shift.place(Frame {
        left,
        top,
        right: left + number(size, "cx")?,
        bottom: top + number(size, "cy")?,
    }))
}

pub(super) struct Role {
    pub(super) kind: String,
    index: Option<String>,
}

impl Role {
    pub(super) fn of(shape: Element<'_>) -> Option<Self> {
        let place = shape
            .children()
            .find_map(|node| node.down(&["p:nvPr", "p:ph"]))?;
        Some(Self {
            kind: place.attr("type").unwrap_or("obj").to_owned(),
            index: place.attr("idx").map(str::to_owned),
        })
    }

    pub(super) fn is_title(&self) -> bool {
        matches!(self.kind.as_str(), "title" | "ctrTitle")
    }

    pub(super) fn opens_a_part(&self) -> bool {
        self.kind == "ctrTitle"
    }

    pub(super) fn is_furniture(&self) -> bool {
        matches!(self.kind.as_str(), "dt" | "ftr" | "hdr" | "sldNum")
    }

    fn family(&self) -> &str {
        match self.kind.as_str() {
            "title" | "ctrTitle" => "title",
            "dt" | "ftr" | "hdr" | "sldNum" => &self.kind,
            _ => "body",
        }
    }
}

struct Place {
    role: Role,
    frame: Option<Frame>,
    style: TextStyle,
}

fn places_in(tree: &Tree) -> Vec<Place> {
    let shapes = tree.root().down(&["p:cSld", "p:spTree"]);
    let shapes = shapes.into_iter().flat_map(Element::children);
    let place = |shape: Element<'_>| {
        Some(Place {
            role: Role::of(shape)?,
            frame: frame_of(shape, Shift::NONE),
            style: TextStyle::read(shape.down(&["p:txBody", "a:lstStyle"])),
        })
    };
    shapes.filter_map(place).collect()
}

#[derive(Default)]
pub(super) struct Master {
    places: Vec<Place>,
    title: TextStyle,
    body: TextStyle,
    other: TextStyle,
}

impl Master {
    pub(super) fn read(tree: &Tree, usual: &TextStyle) -> Self {
        let style = |name: &str| {
            let style = tree.root().down(&["p:txStyles", name]);
            TextStyle::read(style).over(usual)
        };
        Self {
            places: places_in(tree),
            title: style("p:titleStyle"),
            body: style("p:bodyStyle"),
            other: style("p:otherStyle"),
        }
    }
}

#[derive(Default)]
pub(super) struct Layout {
    pub(super) kind: String,
    places: Vec<Place>,
    master: Rc<Master>,
}

impl Layout {
    pub(super) fn read(tree: &Tree, master: Rc<Master>) -> Self {
        Self {
            kind: tree.root().attr("type").unwrap_or_default().to_owned(),
            places: places_in(tree),
            master,
        }
    }

    pub(super) fn inherited(&self, role: Option<&Role>) -> (Option<Frame>, TextStyle) {
        let Some(role) = role else {
            return (None, self.master.other.clone());
        };
        let same_index = |place: &&Place| role.index.is_some() && place.role.index == role.index;
        let same_kind = |place: &&Place| place.role.kind == role.kind;
        let same_family = |place: &&Place| place.role.family() == role.family();
        let above = self.places.iter().find(same_index);
        let above = above.or_else(|| self.places.iter().find(same_kind));
        let master = self.master.places.iter().find(same_kind);
        let master = master.or_else(|| self.master.places.iter().find(same_family));
        let written = match role.family() {
            "title" => &self.master.title,
            "body" => &self.master.body,
            _ => &self.master.other,
        };
        let mut style = written.clone();
        for place in [master, above].into_iter().flatten() {
            style = place.style.clone().over(&style);
        }
        let frame = |place: Option<&Place>| place.and_then(|place| place.frame);
        (frame(above).or_else(|| frame(master)), style)
    }
}
