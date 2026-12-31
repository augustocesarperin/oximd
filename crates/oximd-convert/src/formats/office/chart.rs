use oximd_markdown::Block;

use super::drawing::words_of;
use super::number_formats::Format;
use super::xml::{Element, Tree};

const MOST_POINTS: usize = 1 << 16;

struct Series {
    name: String,
    labels: Vec<String>,
    values: Vec<String>,
}

pub(super) fn title(tree: &Tree) -> Option<String> {
    let root = tree.root();
    let chart = root.child("c:chart").or_else(|| root.child("cx:chart"));
    chart.and_then(title_of)
}

fn title_of(node: Element<'_>) -> Option<String> {
    let title = node.child("c:title").or_else(|| node.child("cx:title"))?;
    let plain = title.down(&["cx:tx", "cx:txData", "cx:v"]);
    let plain = plain.map(|text| text.text().trim().to_owned());
    let mut names = [Some(words_of(title)), plain].into_iter().flatten();
    names.find(|name| !name.is_empty())
}

pub(super) fn blocks(tree: &Tree) -> Vec<Block> {
    let root = tree.root();
    if let Some(chart) = root.child("cx:chart") {
        let name = title_of(chart).unwrap_or_default();
        return table_under(name, String::new(), &series_since_2016(root, chart));
    }
    let Some(chart) = root.child("c:chart") else {
        return Vec::new();
    };
    let plot = chart.child("c:plotArea");
    let axes = |name: &str| {
        let axes = plot.into_iter().flat_map(Element::children);
        axes.filter(|axis| axis.is(name)).find_map(title_of)
    };
    let series: Vec<Series> = plot
        .into_iter()
        .flat_map(Element::children)
        .flat_map(|kind| kind.all("c:ser"))
        .map(Series::read)
        .filter(|series| !series.values.is_empty())
        .collect();
    let values = axes("c:valAx");
    let mut name = title_of(chart).unwrap_or_default();
    if let Some(values) = values.filter(|values| *values != name) {
        name = if name.is_empty() {
            values
        } else {
            format!("{name} ({values})")
        };
    }
    let head = axes("c:catAx").or_else(|| axes("c:dateAx"));
    table_under(name, head.unwrap_or_default(), &series)
}

fn table_under(name: String, head: String, series: &[Series]) -> Vec<Block> {
    let mut blocks = Vec::new();
    if !name.is_empty() {
        blocks.push(Block::Paragraph(format!("**{name}**")));
    }
    if !series.is_empty() {
        blocks.push(Block::Table(grid(series, head)));
    }
    blocks
}

fn series_since_2016(root: Element<'_>, chart: Element<'_>) -> Vec<Series> {
    let data_of = |series: Element<'_>| {
        let wanted = series.child("cx:dataId")?.attr("val");
        let mut all = root.child("cx:chartData")?.all("cx:data");
        all.find(|data| data.attr("id") == wanted)
    };
    let region = chart.down(&["cx:plotArea", "cx:plotAreaRegion"]);
    let series = region
        .into_iter()
        .flat_map(|region| region.all("cx:series"));
    series
        .filter_map(|series| {
            let data = data_of(series)?;
            let points = |kind| data.child(kind).map_or_else(Vec::new, points_of);
            let name = series.down(&["cx:tx", "cx:txData", "cx:v"]);
            Some(Series {
                name: name.map_or_else(String::new, |name| name.text().trim().to_owned()),
                labels: points("cx:strDim"),
                values: points("cx:numDim"),
            })
        })
        .filter(|series| !series.values.is_empty())
        .collect()
}

impl Series {
    fn read(node: Element<'_>) -> Self {
        let points = |names: &[&str]| {
            names
                .iter()
                .find_map(|name| node.child(name))
                .map_or_else(Vec::new, points_of)
        };
        Self {
            name: points(&["c:tx"]).join(" "),
            labels: points(&["c:cat", "c:xVal"]),
            values: points(&["c:val", "c:yVal"]),
        }
    }
}

fn points_of(data: Element<'_>) -> Vec<String> {
    let is_a_level = |node: &Element<'_>| node.is("c:lvl") || node.is("cx:lvl");
    let levels: Vec<Element<'_>> = data.descendants().filter(is_a_level).collect();
    if levels.is_empty() {
        return points_in(data);
    }
    let mut levels: Vec<Vec<String>> = levels.into_iter().map(points_in).collect();
    let longest = levels.iter().map(Vec::len).max().unwrap_or(0);
    for level in levels.iter_mut().skip(1) {
        level.resize(longest, String::new());
        for at in 1..longest {
            if level[at].is_empty() {
                level[at] = level[at - 1].clone();
            }
        }
    }
    let label = |at: usize| {
        let names = levels.iter().rev().filter_map(|level| level.get(at));
        let names = names.filter(|name| !name.is_empty()).map(String::as_str);
        names.collect::<Vec<_>>().join(" / ")
    };
    (0..longest).map(label).collect()
}

fn points_in(data: Element<'_>) -> Vec<String> {
    let format = data.descendants().find(|node| node.is("c:formatCode"));
    let format = data.attr("formatCode").or(format.map(Element::text));
    let format = format.map(Format::new);
    let written = |value: Element<'_>| {
        let text = value.text().trim();
        match (&format, text.parse()) {
            (Some(format), Ok(number)) => format.number(number, false),
            _ => text.to_owned(),
        }
    };
    let mut points = Vec::new();
    for node in data.descendants() {
        if node.is("c:v") && points.is_empty() {
            points.push(written(node));
        }
        let value = match node.name() {
            "c:pt" => node.child("c:v"),
            "cx:pt" => Some(node),
            _ => None,
        };
        if let Some(value) = value
            && let Some(at) = node.attr("idx").and_then(|at| at.parse::<usize>().ok())
            && at < MOST_POINTS
        {
            if points.len() <= at {
                points.resize(at + 1, String::new());
            }
            points[at] = written(value);
        }
    }
    points
}

fn grid(series: &[Series], head: String) -> Vec<Vec<String>> {
    let labels = series
        .iter()
        .map(|series| &series.labels)
        .find(|labels| !labels.is_empty());
    let share_labels = series
        .iter()
        .all(|series| series.labels.is_empty() || Some(&series.labels) == labels);
    if !share_labels {
        let mut grid = vec![vec![String::new(), head, String::new()]];
        for series in series {
            for (at, value) in series.values.iter().enumerate() {
                let label = series.labels.get(at).cloned().unwrap_or_default();
                grid.push(vec![series.name.clone(), label, value.clone()]);
            }
        }
        return grid;
    }
    let mut first = vec![head];
    first.extend(series.iter().map(|series| series.name.clone()));
    let longest = series.iter().map(|series| series.values.len()).max();
    let mut grid = vec![first];
    for at in 0..longest.unwrap_or(0) {
        let label = labels.and_then(|labels| labels.get(at)).cloned();
        let mut row = vec![label.unwrap_or_default()];
        let value = |series: &Series| series.values.get(at).cloned().unwrap_or_default();
        row.extend(series.iter().map(value));
        if row.iter().any(|cell| !cell.is_empty()) {
            grid.push(row);
        }
    }
    grid
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_markdown::render_blocks;

    fn written(inner: &str) -> String {
        let source = format!(
            "<c:chartSpace xmlns:c='http://schemas.openxmlformats.org/drawingml/2006/chart'
                xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main'>
             <c:chart>{inner}</c:chart></c:chartSpace>"
        );
        render_blocks(&blocks(&Tree::parse(source.as_bytes()).unwrap()))
    }

    fn cache(kind: &str, name: &str, points: &[&str]) -> String {
        let points: String = points
            .iter()
            .enumerate()
            .filter(|(_, point)| !point.is_empty())
            .map(|(at, point)| format!("<c:pt idx='{at}'><c:v>{point}</c:v></c:pt>"))
            .collect();
        format!(
            "<c:{name}><c:{kind}Ref><c:f>S!A1</c:f><c:{kind}Cache>{points}</c:{kind}Cache></c:{kind}Ref></c:{name}>"
        )
    }

    fn title(text: &str) -> String {
        format!(
            "<c:title><c:tx><c:rich><a:p><a:r><a:t>{text}</a:t></a:r></a:p></c:rich></c:tx></c:title>"
        )
    }

    #[test]
    fn a_chart_is_its_title_and_the_table_it_was_drawn_from() {
        let series = |name: &str, values: &[&str]| {
            format!(
                "<c:ser>{}{}{}</c:ser>",
                cache("str", "tx", &[name]),
                cache("str", "cat", &["North", "South", "East"]),
                cache("num", "val", values)
            )
        };
        assert_eq!(
            written(&format!(
                "{}<c:plotArea><c:barChart>{}{}</c:barChart><c:catAx>{}</c:catAx><c:valAx>{}</c:valAx></c:plotArea>",
                title("Sales"),
                series("2024", &["10", "", "30"]),
                series("2025", &["11", "22"]),
                title("Region"),
                title("USD million")
            )),
            "**Sales (USD million)**\n\n| Region | 2024 | 2025 |\n| --- | --- | --- |\n| North | 10 | 11 |\n| South | | 22 |\n| East | 30 | |"
        );
    }

    #[test]
    fn a_chart_of_the_kinds_added_in_2016_is_read_as_well() {
        let level = |settings: &str, points: &[&str]| {
            let points = points.iter().enumerate();
            let points = points.map(|(at, point)| format!("<cx:pt idx='{at}'>{point}</cx:pt>"));
            format!("<cx:lvl {settings}>{}</cx:lvl>", points.collect::<String>())
        };
        let source = format!(
            "<cx:chartSpace xmlns:cx='http://schemas.microsoft.com/office/drawing/2014/chartex'>
             <cx:chartData><cx:data id='0'><cx:strDim type='cat'>{}{}</cx:strDim>
             <cx:numDim type='size'>{}</cx:numDim></cx:data></cx:chartData>
             <cx:chart><cx:title><cx:tx><cx:txData><cx:v>Stock</cx:v></cx:txData></cx:tx></cx:title>
             <cx:plotArea><cx:plotAreaRegion><cx:series layoutId='treemap'>
             <cx:tx><cx:txData><cx:v>Units</cx:v></cx:txData></cx:tx><cx:dataId val='0'/>
             </cx:series></cx:plotAreaRegion></cx:plotArea></cx:chart></cx:chartSpace>",
            level("", &["Oak", "", "Elm"]),
            level("", &["Trees", "Moss", "Trees"]),
            level("formatCode='#,##0'", &["1200", "7", "30"]),
        );
        let tree = Tree::parse(source.as_bytes()).unwrap();
        assert_eq!(super::title(&tree).as_deref(), Some("Stock"));
        assert_eq!(
            render_blocks(&blocks(&tree)),
            "**Stock**\n\n| | Units |\n| --- | --- |\n| Trees / Oak | 1,200 |\n| Moss | 7 |\n| Trees / Elm | 30 |"
        );
    }

    #[test]
    fn values_are_written_in_the_format_of_the_chart() {
        let values = "<c:val><c:numRef><c:numCache><c:formatCode>0.0%</c:formatCode>
            <c:pt idx='0'><c:v>0.123456</c:v></c:pt></c:numCache></c:numRef></c:val>";
        assert_eq!(
            written(&format!(
                "<c:plotArea><c:pieChart><c:ser>{}{}{values}</c:ser></c:pieChart></c:plotArea>",
                cache("str", "tx", &["Share"]),
                cache("str", "cat", &["North"]),
            )),
            "| | Share |\n| --- | --- |\n| North | 12.3% |"
        );
    }

    #[test]
    fn series_measured_at_different_points_stand_one_after_the_other() {
        let series = |name: &str, x: &[&str], y: &[&str]| {
            format!(
                "<c:ser>{}{}{}</c:ser>",
                cache("str", "tx", &[name]),
                cache("num", "xVal", x),
                cache("num", "yVal", y)
            )
        };
        assert_eq!(
            written(&format!(
                "<c:plotArea><c:scatterChart>{}{}</c:scatterChart></c:plotArea>",
                series("A", &["1", "2"], &["5", "6"]),
                series("B", &["3"], &["7"])
            )),
            "| | | |\n| --- | --- | --- |\n| A | 1 | 5 |\n| A | 2 | 6 |\n| B | 3 | 7 |"
        );
    }

    #[test]
    fn categories_in_levels_are_named_from_the_outside_in() {
        let level = |points: &[(usize, &str)]| {
            let points = points
                .iter()
                .map(|(at, name)| format!("<c:pt idx='{at}'><c:v>{name}</c:v></c:pt>"));
            format!("<c:lvl>{}</c:lvl>", points.collect::<String>())
        };
        assert_eq!(
            written(&format!(
                "<c:plotArea><c:barChart><c:ser>{}<c:cat><c:multiLvlStrRef><c:multiLvlStrCache>{}{}</c:multiLvlStrCache></c:multiLvlStrRef></c:cat>{}</c:ser></c:barChart></c:plotArea>",
                cache("str", "tx", &["Sold"]),
                level(&[(0, "Q1"), (1, "Q2"), (2, "Q1")]),
                level(&[(0, "2024"), (2, "2025")]),
                cache("num", "val", &["1", "2", "3"])
            )),
            "| | Sold |\n| --- | --- |\n| 2024 / Q1 | 1 |\n| 2024 / Q2 | 2 |\n| 2025 / Q1 | 3 |"
        );
    }
}
