use super::*;

fn convert_html_to_markdown(
    input_path: &str,
    output_md: &str,
    export_images: bool,
) -> Result<String, Error> {
    Ok(extract_html(input_path, output_md, export_images, false, false)?.markdown(false, false))
}

#[test]
fn linked_callout_is_not_a_literal_part_of_code() {
    let md = markdown(
        r##"<pre>return 42;<a class="co" href="#ex"><img src="7.png" alt="7"></a></pre>
        <p id="ex"><a class="co" href="#snippet"><img src="7.png" alt="7"></a> Explanation</p>"##,
    );
    assert!(
        md.contains("return 42;\n") && md.contains("7 Explanation"),
        "{md}"
    );
    assert!(!md.contains("7.png"));
}

#[test]
fn referenced_note_survives_main_content_selection() {
    let md = markdown(
        r##"<main><p>Results<a role="doc-noteref" href="#n">1</a>.</p></main>
        <aside role="doc-footnote" id="n">Only 12 people replied.</aside>
        <aside role="doc-footnote" id="other">Unrelated.</aside>"##,
    );
    assert_eq!(
        md.matches("[^1]: Only 12 people replied.").count(),
        1,
        "{md}"
    );
    assert!(!md.contains("Unrelated"));
}

#[test]
fn a_table_with_a_line_of_code_in_every_row_is_a_listing_with_its_marks_behind_the_lines() {
    let style = "<style>.line { font-family: monospace } .mark { font-family: Courier }</style>";
    let table = |rows: &[(&str, &str)]| {
        let row = |(mark, line): &(&str, &str)| {
            format!(r#"<tr><td class="mark">{mark}</td><td class="line">{line}</td></tr>"#)
        };
        let rows: String = rows.iter().map(row).collect();
        markdown(&format!("{style}<p>So:</p><table>{rows}</table>"))
    };
    assert_eq!(
        table(&[
            ("&nbsp;", "loop {"),
            ("①", "    <b>if</b> done { break }"),
            ("&nbsp;", ""),
            ("&nbsp;", "}"),
        ]),
        "So:\n\n```\nloop {\n    if done { break } ①\n\n}\n```"
    );
    let described = table(&[("run", "Starts it"), ("stop", "Ends it")]);
    assert!(described.contains("| --- | --- |"), "{described}");
}

#[test]
fn lines_of_code_are_set_in_as_far_as_their_styles_set_them() {
    let style = "<style>.a, .b, .c { font-family: Courier } .a { margin: 0 0 0 1% } \
        .b { margin-left: 5.4% } .c { margin-left: 1%; text-indent: 8.8% }</style>";
    let line = |(class, text): (&str, &str)| format!(r#"<p class="{class}">{text}</p>"#);
    let lines = [
        ("a", "def sign(x):"),
        ("b", "if x &lt; 0:"),
        ("c", "return -1"),
        ("a", "&nbsp;"),
        ("b", "return 1"),
    ];
    assert_eq!(
        markdown(&(style.to_string() + &lines.map(line).concat())),
        "```\ndef sign(x):\n    if x < 0:\n        return -1\n\n    return 1\n```"
    );
    assert_eq!(
        markdown(
            r#"<div style="font-family: monospace"><p style="margin-left: 1em">do {</p>
            <p style="margin-left: 2em">step();</p><p style="margin-left: 1em">}</p></div>"#
        ),
        "```\ndo {\n  step();\n}\n```"
    );
}

#[test]
fn hidden_rows_and_cells_do_not_leak_or_shift_values() {
    let md = markdown(
        r#"<table><thead><tr><th>Name</th><th>A</th><th>B</th></tr></thead>
      <tbody hidden><tr><td>Old</td><td>8</td><td>3</td></tr></tbody>
      <tbody><tr hidden><td>Draft</td><td>1</td><td>1</td></tr>
      <tr><td>Final</td><td aria-hidden="true">99</td><td>5</td></tr></tbody></table>"#,
    );
    assert!(!md.contains("Old") && !md.contains("Draft") && !md.contains("99"));
    assert!(md.contains("| Final | | 5 |"), "{md}");
}

#[test]
fn a_subscript_stays_distinct_from_an_ordinary_digit() {
    let md = markdown("<p>x<sub>12</sub> and x12. H<sub>2</sub>O, x<sub>i</sub><sup>2</sup>.</p>");
    assert_eq!(md, "x_12 and x12. H_2O, x_i^2.");
}

#[test]
fn blank_math_alternatives_do_not_erase_the_expression() {
    let output = markdown(r#"<p><math alttext=" "><mfrac><mn>1</mn><mn>3</mn></mfrac></math></p>"#);
    assert!(output.contains(r"\frac{1}{3}"), "{output}");
    let alternate = markdown(
        r#"<p><math><semantics><mi>x</mi><annotation encoding="text/plain">bad</annotation><annotation encoding="application/x-tex"> </annotation><annotation encoding="TeX">x_1</annotation></semantics></math></p>"#,
    );
    assert!(alternate.contains("$x_1$"), "{alternate}");
}

#[test]
fn heading_spans_keep_the_gap_specified_by_the_stylesheet() {
    let md = markdown(
        r##"<style>.part { margin-right: .8em } .title {margin-left: 1ex}</style>
    <h1><span>1</span><span class="title">Foundations</span></h1>
    <h2><span>2</span><span style="margin:0 0 0 1rem">Graphs</span></h2>
    <h2 id="intro"><span class="part">5.5</span><span>Compilation</span></h2>
    <h2><span style="margin-inline-end: 6px">A</span>  Title</h2>
    <h2><span class="part" style="margin:0">3</span>D</h2>
    <h2><span>H</span><span>TML</span></h2>
    <p><a href="#intro">See</a> <span class="part">5</span>V</p>"##,
    );
    assert_eq!(
        md,
        "# 1 Foundations\n\n## 2 Graphs\n\n## 5.5 Compilation\n\n## A Title\n\n## 3D\n\n## HTML\n\n[See](#55-compilation) 5V"
    );
}

#[test]
fn headings_take_their_level_from_nested_sections() {
    let md = markdown(
        "<section><h1>Chapter</h1><p>Intro.</p><section><h1>Part</h1><p>Body.</p><section><h2>Detail</h2><p>More.</p></section></section></section>",
    );
    let headings: Vec<&str> = md.lines().filter(|line| line.starts_with('#')).collect();
    assert_eq!(headings, vec!["# Chapter", "## Part", "### Detail"]);
}

#[test]
fn a_page_with_one_section_keeps_its_heading_tags() {
    let md = markdown("<section><h1>Title</h1><p>Intro.</p><h2>Topic</h2><p>Body.</p></section>");
    let headings: Vec<&str> = md.lines().filter(|line| line.starts_with('#')).collect();
    assert_eq!(headings, vec!["# Title", "## Topic"]);
}

fn markdown(source: &str) -> String {
    oximd_markdown::render_blocks(&page_blocks(
        source,
        false,
        "page.html",
        false,
        &mut |_, _| None,
    ))
}

#[test]
fn code_images_only_request_a_reading_without_useful_alternate_text() {
    let mut calls = Vec::new();
    let source = concat!(
        r#"<pre>print("<img src='a.jpg' alt='Image'>")</pre>"#,
        r#"<code>sum = <img src='b.jpg' alt='Image'> + <img src='c.jpg' alt='Image'></code>"#,
        r#"<pre><img src='d.jpg' alt='text'><img src='e.jpg' alt=''></pre>"#,
    );
    let blocks = page_blocks(source, false, "page.html", false, &mut |src, usage| {
        assert_eq!(usage, ImageUse::Code);
        calls.push(src.to_string());
        match src {
            "a.jpg" => Some("你好".to_string()),
            "b.jpg" => Some("λ".to_string()),
            _ => None,
        }
    });
    let text = oximd_markdown::render_blocks(&blocks);
    assert!(text.contains("print(\"你好\")"), "{text}");
    assert!(text.contains("sum = λ + ⟦image:c.jpg⟧"), "{text}");
    assert!(text.contains("text"), "{text}");
    assert_eq!(calls, ["a.jpg", "b.jpg", "c.jpg"]);
}

#[test]
fn the_same_code_image_is_read_only_once_across_chapters() {
    let image = image::load_from_memory(include_bytes!("../../../../oximd-ocr/tests/line.png"))
        .unwrap()
        .crop_imm(445, 23, 81, 47);
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    let mut assets = Assets::new("out.md", false, true);
    let first = assets.resolve("chapter", "../op.png", ImageUse::Code, |_| {
        Some(bytes.into_inner())
    });
    assert_eq!(first.as_deref(), Some("ação"));
    let next = assets.resolve("", "op.png", ImageUse::Code, |_| panic!("already read"));
    assert_eq!(next, first);
    for url in ["https://example.org/op.png", "//example.org/op.png"] {
        assert_eq!(
            assets.resolve("", url, ImageUse::Code, |_| panic!("remote")),
            None
        );
    }
}

#[test]
fn glyph_resolution_never_loads_when_disabled_and_caches_misses() {
    let mut off = Assets::new("out.md", false, false);
    assert_eq!(
        off.resolve("", "a.jpg", ImageUse::Code, |_| panic!("disabled")),
        None
    );
    let mut enabled = Assets::new("out.md", false, true);
    assert_eq!(
        enabled.resolve("", "a.jpg", ImageUse::Code, |_| Some(vec![1; 10])),
        None
    );
    assert_eq!(
        enabled.resolve("", "a.jpg", ImageUse::Code, |_| panic!("cached")),
        None
    );
    assert_eq!(
        enabled.resolve("", "a.jpg", ImageUse::Asset, |_| panic!("no export")),
        None
    );
}

#[test]
fn image_glyphs_inside_code_do_not_vanish() {
    let text = markdown(concat!(
        r#"<pre>print("Olá, <span><img src="letters.png" alt="世界"/></span>")</pre>"#,
        r#"<p>Use <code>x<img src="op.jpg" alt="≠"/>0</code> here.</p>"#,
        r#"<pre>x<img src="blank.png" alt=""/>y<img src="unknown.png"/></pre>"#,
        r#"<pre>z<img hidden src="hidden.png" alt="hidden"/></pre>"#,
    ));
    assert!(text.contains("print(\"Olá, 世界\")"), "{text}");
    assert!(text.contains("x≠0"), "{text}");
    assert!(text.contains("xy⟦image:unknown.png⟧"), "{text}");
    assert!(!text.contains("hidden") && !text.contains("blank"));
}

#[test]
fn repeated_glyphs_do_not_turn_into_missing_images() {
    let md = markdown(&"<pre>x<img src='op.png' alt='≠'>0</pre>".repeat(4));
    assert_eq!(md.matches("x≠0").count(), 4, "{md}");
}

#[test]
fn placeholder_image_labels_are_not_descriptions() {
    let md = markdown(concat!(
        r#"<p><a href="https://x.test/share"><img src="a.png" alt="Image"></a> A</p>"#,
        r#"<p><img src="b.png" alt="image"> B</p><p><img src="c.png" alt="Image"> C</p>"#,
        r#"<p><img src="d (1).png" alt="Two slices"> D <img src="data:image/png;base64,AA" alt="Logo"></p>"#,
        "<pre><code>![Image](path/to/img.png)</code></pre>",
    ));
    assert_eq!(
        md,
        "A\n\nB\n\nC\n\n![Two slices](d%20%281%29.png) D\n\n```\n![Image](path/to/img.png)\n```"
    );
}

#[test]
fn a_note_that_opens_with_a_page_marker_keeps_the_label_of_its_reference() {
    let html = "<p>Tools by Don Roberts<sup><a href=\"#en11a\" id=\"en11\">11</a></sup>.</p>\
            <p class=\"footnote\"><a id=\"page_398\"></a><sup><a href=\"#en11\" id=\"en11a\">11</a></sup> \
            Roberts, Don. An Automated Refactoring Tool.</p>";
    assert_eq!(
        markdown(html),
        "Tools by Don Roberts[^1].\n\n[^1]: Roberts, Don. An Automated Refactoring Tool."
    );
}

#[test]
fn a_flat_list_is_split_into_items_but_a_code_example_is_not() {
    let html = "<p>Pick: ❍ Tea ❍ Coffee</p><p><code>❍ Water ❍ Milk</code></p>";
    assert_eq!(markdown(html), "Pick:\n- Tea\n- Coffee\n\n`❍ Water ❍ Milk`");
}

#[test]
fn paragraphs_written_with_a_bullet_glyph_become_one_list() {
    let html = "<p>Some common names:</p>\
            <p>\u{2022} <code>from</code>\u{2014}A <em>type-conversion</em> method</p>\
            <p>\u{2022}\u{a0}<code>of</code>\u{2014}An aggregation method</p>\
            <p>After the list.</p>\
            <p>\u{2022}Not an item without its space</p>";
    assert_eq!(
        markdown(html),
        "Some common names:\n\
             - `from`\u{2014}A *type-conversion* method\n\
             - `of`\u{2014}An aggregation method\n\n\
             After the list.\n\n\
             \u{2022}Not an item without its space"
    );
}

#[test]
fn emphasis_closing_one_paragraph_does_not_reach_into_the_next() {
    let md = markdown("<p><b>Warning</b></p><p>He said \u{201c}<b>x</b>\u{201d}</p>");
    assert_eq!(md, "**Warning**\n\nHe said \u{201c}**x**\u{201d}");
}

#[test]
fn adjacent_emphasis_reads_as_one_span() {
    assert_eq!(
        markdown("<p><i>A</i><i>B</i><i>C</i> and <b>x</b> <b>y</b></p>").trim(),
        "*ABC* and **x** **y**"
    );
}

#[test]
fn an_image_keeps_its_alt_text_and_a_bare_image_is_dropped() {
    let md = markdown(
        r#"<p>See <img src="sales chart.png" alt="Q3 sales"> and <img src="dot.png"></p>"#,
    );
    assert_eq!(md.trim(), "See ![Q3 sales](sales%20chart.png) and");
}

#[test]
fn text_set_at_zero_size_is_hidden() {
    let hidden = [
        r#"<div style="font-size: 0px"><span>secret words</span></div>"#,
        r#"<div style="font-size:0 !important">secret words</div>"#,
        r#"<div style="font-size:0rem">secret words</div>"#,
        r#"<div style="font-size:0%">secret words</div>"#,
        r#"<div style="font-size:0">secret words<span style="font-size:1px">.</span></div>"#,
        r#"<div style="font-size:0"><span style="font-size:1em">secret words</span></div>"#,
        r#"<pre>ls<span style="font-size:0"> secret words</span></pre>"#,
        r#"<ul><li>one</li><li style="font-size:0">secret words</li></ul>"#,
        r#"<style>.tiny { font-size: 0 }</style><p class="tiny">secret words</p>"#,
    ];
    for html in hidden {
        let md = markdown(&format!("<p>shown</p>{html}"));
        assert!(!md.contains("secret"), "{html} -> {md}");
        assert!(md.contains("shown"), "{html} -> {md}");
    }
}

#[test]
fn text_sized_again_inside_a_zero_size_container_is_shown() {
    let shown = [
        r#"<div style="font-size:0"><div style="font-size:16px">Pricing</div></div>"#,
        r#"<style>.col { font-size: 16px }</style><div style="font-size:0"><div class="col">Pricing</div></div>"#,
        r#"<div style="font-size:0"><div class="col">Pricing</div></div>"#,
        r#"<div style="font-size:0;font-size:12px">Pricing</div>"#,
    ];
    for html in shown {
        assert_eq!(markdown(html), "Pricing", "{html}");
    }
}

#[test]
fn an_inline_or_script_image_source_is_never_written() {
    assert_eq!(
        markdown(r#"<p>A <img src="DATA:image/png;base64,AAAA" alt="Logo"> B</p>"#),
        "A B"
    );
    assert_eq!(
        markdown(r#"<p>A <img src="JavaScript:alert(1)" alt="Logo"> B</p>"#),
        "A B"
    );
    assert_eq!(
        markdown("<p><img src=\"a b\tc<d>.png\" alt=\"Plot\"></p>"),
        "![Plot](a%20bc%3Cd%3E.png)"
    );
}

#[test]
fn a_bracketed_placeholder_alt_shared_by_many_images_is_dropped() {
    let md = markdown(
        r#"<p>A <img src="1.png" alt="[image]"></p><p>B <img src="2.png" alt="[image]"></p><p>C <img src="3.png" alt="[image]"></p>"#,
    );
    assert_eq!(md, "A\n\nB\n\nC");
}

#[test]
fn headings_paragraphs_and_inline_marks() {
    let md = markdown(
        "<h1>Title</h1><p>Some <em>emphasis</em>, <strong>bold</strong> and <code>x &lt; y</code>.</p>",
    );
    assert_eq!(md, "# Title\n\nSome *emphasis*, **bold** and `x < y`.");
}

#[test]
fn markup_whitespace_collapses_and_spaces_stay_outside_marks() {
    let md =
        markdown("<p>\n  one<em> two </em>three\n  <b></b> four<code>a</code><code>()</code></p>");
    assert_eq!(md, "one *two* three four`a()`");
}

#[test]
fn listings_keep_their_text_and_declared_language() {
    let md = markdown(
        "<pre class=\"language-rust\"><code>fn main() {\n    let v: Vec&lt;u8&gt; = vec![];\n}\n</code></pre>\
             <div class=\"highlight-python\"><pre>print(1)</pre></div>\
             <pre data-code-language=\"sql\">SELECT 1;</pre><pre>```\nnested\n```</pre>",
    );
    assert_eq!(
        md,
        "```rust\nfn main() {\n    let v: Vec<u8> = vec![];\n}\n```\n\n```python\nprint(1)\n```\n\n```sql\nSELECT 1;\n```\n\n````\n```\nnested\n```\n````"
    );
}

#[test]
fn a_font_on_code_does_not_turn_an_unrelated_container_into_code() {
    assert_eq!(
        markdown(
            r#"<style>article code.sample {font-family: monospace}</style><div class="sample"><p>Ordinary prose.</p></div>"#
        ),
        "Ordinary prose."
    );
}

#[test]
fn code_paragraphs_preserve_breaks_and_indentation() {
    let source = r#"<p class="pre">&nbsp;List&lt;T&gt; items() {<br>&nbsp;&nbsp;&nbsp;return result;<br>&nbsp;}</p><p>Text.</p><style>p.src{white-space:pre-wrap;font-family:monospace}</style><p class="src">first
    second</p>"#;
    assert_eq!(
        markdown(source),
        "```\n List<T> items() {\n   return result;\n }\n```\n\nText.\n\n```\nfirst\n    second\n```"
    );
}

#[test]
fn monospace_classes_mark_listings_and_inline_code() {
    let md = markdown(
        r#"<style>.programs, .pre { font-family: "Courier New", monospace } .literal { font-family: UbuntuMono }</style>
            <p>Run <span class="literal">python3</span> first:</p>
            <p class="programs">$ <span class="codestrong">python --version</span><br/>Python 3.8.2</p>
            <p class="pre">def f():</p><p class="pre">&#160;&#160;&#160;&#160;return 1</p>"#,
    );
    assert_eq!(
        md,
        "Run `python3` first:\n\n```\n$ python --version\nPython 3.8.2\n```\n\n```\ndef f():\n    return 1\n```"
    );
}

#[test]
fn lists_nest_and_keep_their_numbers() {
    let md = markdown(
        "<ul><li>one<ul><li>inner</li></ul></li><li><p>two</p><p>more</p></li></ul><ol start=\"3\"><li>three</li><li>four</li></ol>",
    );
    assert_eq!(
        md,
        "- one\n  - inner\n\n- two\n\n  more\n\n3. three\n4. four"
    );
}

#[test]
fn data_tables_become_pipe_tables_and_layout_tables_unwrap() {
    let md = markdown(
        "<table><caption>Prices</caption><tr><th>Name</th><th colspan=\"2\">Qty | unit</th></tr>\
             <tr><td>Apple</td><td>3</td><td>kg</td></tr></table>\
             <table><tr><td><pre>let x = 1;</pre></td><td>a callout</td></tr><tr><td>b</td><td>c</td></tr></table>\
             <table><tr><td>Constants:</td><td><code>true  false</code></td></tr></table>\
             <table><tr><td><p>Note</p><ul><li>a boxed list</li></ul></td></tr></table>",
    );
    assert_eq!(
        md,
        "Prices\n\n| Name | Qty \\| unit | |\n| --- | --- | --- |\n| Apple | 3 | kg |\n\n```\nlet x = 1;\n```\n\na callout\n\nb\n\nc\n\nConstants: `true false`\n\nNote\n- a boxed list"
    );
}

#[test]
fn a_table_that_a_few_cells_would_stretch_over_a_large_grid_is_written_row_by_row() {
    let table = |rows: String| markdown(&format!("<table>{rows}</table>"));
    let wide = |cells: usize| format!("<tr>{}</tr>", "<td>a</td>".repeat(cells));
    let uneven = table(wide(300) + &"<tr><td>b</td></tr>".repeat(300));
    assert_eq!(
        uneven,
        [vec!["a"; 300].join(" "), vec!["b"; 300].join("\n\n")].join("\n\n")
    );
    let spanned =
        table(wide(299) + "<tr><td>c</td><td colspan=9>d</td></tr>" + &wide(299).repeat(300));
    assert!(spanned.starts_with("| a |") && spanned.contains("| c | d | |"));
}

#[test]
fn notes_are_numbered_and_lose_their_back_links() {
    let md = markdown(
        r##"<p>A claim<a data-type="noteref" id="r1" href="#n1">1</a> and another<sup><a href="#cite-2">[2]</a></sup>.</p>
            <aside data-type="footnote" id="n1"><p><sup><a href="#r1">1</a></sup> First note.</p></aside>
            <ol class="references"><li id="cite-2"><a href="#ref">^</a> Second note.</li></ol>"##,
    );
    assert_eq!(
        md,
        "A claim[^1] and another[^2].\n\n[^1]: First note.\n[^2]: Second note."
    );
}

#[test]
fn a_note_found_through_the_anchor_inside_it_keeps_its_number() {
    let md = markdown(
        r##"<p>A claim.<sup><a href="#en01a">1</a></sup> Another.<sup><a href="#en02a" id="en02">2</a></sup></p>
            <p class="footnote"><sup><a href="#en01" id="en01a">1</a></sup> First note.</p>
            <p class="footnote"><sup><a href="#en02" id="en02a">2</a></sup> Second note.</p>"##,
    );
    assert_eq!(
        md,
        "A claim.[^1] Another.[^2]\n\n[^1]: First note.\n[^2]: Second note."
    );
}

#[test]
fn untyped_notes_do_not_turn_their_whole_section_into_one_note() {
    let md = markdown(
        r##"<p>First<sup><a href="#n1">1</a></sup> and second<sup><a href="#n2">2</a></sup>.</p>
            <section><p id="n1">One.</p><p id="n2">Two.</p><p>After the notes.</p></section>"##,
    );
    assert_eq!(
        md,
        "First[^1] and second[^2].\n\n[^1]: One.\n[^2]: Two.\n\nAfter the notes."
    );
}

#[test]
fn a_reference_to_an_earlier_note_marker_reuses_its_definition() {
    let md = markdown(
        r##"<p>First<sup><a id="r1" href="#n1">1</a></sup> again<sup><a href="#r1">1</a></sup>.</p>
            <aside role="doc-footnote" id="n1"><a href="#r1">Back</a> A note.</aside>"##,
    );
    assert_eq!(md, "First[^1] again[^1].\n\n[^1]: A note.");
}

#[test]
fn notes_gathered_in_one_container_stay_separate() {
    let md = markdown(
        r##"<p>A<sup><a data-type="noteref" href="#n1" id="n1-marker">1</a></sup> B<sup><a data-type="noteref" href="#n2" id="n2-marker">2</a></sup></p>
            <div data-type="footnotes"><p data-type="footnote" id="n1"><sup><a href="#n1-marker">1</a></sup> One.</p><p data-type="footnote" id="n2"><sup><a href="#n2-marker">2</a></sup> Two.</p></div>"##,
    );
    assert_eq!(md, "A[^1] B[^2]\n\n[^1]: One.\n[^2]: Two.");
}

#[test]
fn a_box_marked_as_one_note_that_holds_several_is_a_list_of_notes() {
    let md = markdown(
        r##"<p>A claim<sup><a id="r1" href="#n1">[1]</a></sup> and another<sup><a id="r2" href="#n2">[2]</a></sup>.</p>
            <div class="footnote"><h4>Footnotes</h4><p><a id="n1" href="#r1">[1]</a> First note.</p><p><a id="n2" href="#r2">[2]</a> Second note.</p></div>
            <p>A third<sup><a id="r3" href="#n3">3</a></sup>.</p>
            <div class="footnote"><h4>Footnotes</h4><div id="n3"><p><a href="#r3">3</a> Third note.</p></div></div>"##,
    );
    assert_eq!(
        md,
        "A claim[^1] and another[^2].\n\n#### Footnotes\n\n[^1]: First note.\n[^2]: Second note.\n\nA third[^3].\n\n#### Footnotes\n\n[^3]: Third note."
    );
    let beside = markdown(
        r##"<main><p>A claim<sup><a id="r1" href="#n1">1</a></sup> and another<sup><a id="r2" href="#n2">2</a></sup>.</p></main>
            <div class="footnote"><p id="n1">1. First note.</p><p id="n2">2. Second note.</p></div>"##,
    );
    assert_eq!(
        beside,
        "A claim[^1] and another[^2].\n\n[^1]: 1. First note.\n[^2]: 2. Second note."
    );
}

#[test]
fn a_note_may_stand_in_the_block_after_its_anchor() {
    let md = markdown(
        r##"<p>A claim<sup><a href="#n1">1</a></sup> and a place<sup><a href="#here">2</a></sup>.</p>
            <p id="n1"> </p><p><span>1</span>First note.</p>
            <p id="here"> </p><p>Text that goes on.</p>"##,
    );
    assert_eq!(
        md,
        "A claim[^1] and a place^2.\n\n[^1]: First note.\n\nText that goes on."
    );
}

#[test]
fn a_star_that_leads_to_a_note_is_its_reference() {
    let md = markdown(
        r##"<p>Paper has its use.<a id="r1" href="#n1">*</a> So has ink.<a id="r2" href="#n2">†</a> Take <a href="#lost">*</a>args.</p>
            <div class="footnote"><p><a id="n1" href="#r1">*</a> First note.</p></div>
            <div class="footnote"><p><a id="n2" href="#r2">†</a> Second note.</p></div>
            <p><a href="#top">↑</a> End.</p>"##,
    );
    assert_eq!(
        md,
        "Paper has its use.[^1] So has ink.[^2] Take \\*args.\n\n[^1]: First note.\n[^2]: Second note.\n\nEnd."
    );
}

#[test]
fn a_note_stays_as_printed_where_its_reference_or_its_text_is_missing() {
    let md = markdown(
        r##"<h2>Risks<sup><a href="#lost">4</a></sup></h2>
            <p>A claim<sup><a href="#lost">4</a></sup>, another<a href="#lost"><sup>*</sup></a> and a word.<sup>3</sup></p>
            <p class="footnote">3. A note without a link.</p>
            <table><tr><td>Port<sup><a data-type="noteref" href="#n1" id="r1">a</a></sup></td><td>22</td></tr>
            <tr><td><p id="n1"><sup><a href="#r1">a</a></sup> Below the table.</p></td></tr></table>"##,
    );
    assert_eq!(
        md,
        "## Risks^4\n\nA claim^4, another^(\\*) and a word.^3\n\n3\\. A note without a link.\n\n| Port^a | 22 |\n| --- | --- |\n| ^a Below the table. | |"
    );
}

#[test]
fn notes_set_as_a_list_of_definitions_meet_their_references() {
    let md = markdown(
        r##"<p>A claim<sup><a id="r1" href="#n1">[1]</a></sup> and another<sup><a id="r2" href="#n2">[2]</a></sup> on ports<sup><a href="#port">3</a></sup>.</p>
            <dl><dt><a id="n1" href="#r1">[1]</a></dt><dd><p>First note.</p></dd><dt><a id="n2" href="#r2">[2]</a></dt><dd><p>Second note.</p></dd></dl>
            <dl><dt id="port">Port</dt><dd>A door of a program.</dd></dl>"##,
    );
    assert_eq!(
        md,
        "A claim[^1] and another[^2] on ports^3.\n\n[^1]: First note.\n[^2]: Second note.\n\nPort\n: A door of a program."
    );
}

#[test]
fn a_note_is_the_paragraph_whose_number_is_marked_as_the_note() {
    let md = markdown(
        r##"<p>A claim<a epub:type="noteref" id="r1" href="#n1"><sup>1</sup></a> and another<a epub:type="noteref" id="r2" href="#n2"><sup>2</sup></a>.</p>
            <section epub:type="footnote"><p><a epub:type="footnote" id="n1" href="#r1">01</a>. First note.</p><p><a epub:type="footnote" id="n2" href="#r2">02</a>. Second note.</p></section>"##,
    );
    assert_eq!(
        md,
        "A claim[^1] and another[^2].\n\n[^1]: First note.\n[^2]: Second note."
    );
}

#[test]
fn the_number_a_note_opens_with_is_its_label_and_no_part_of_its_text() {
    let md = markdown(
        r##"<p>A<sup class="footnote-reference"><a href="#one">1</a></sup> B<sup><a href="#two" id="b">2</a></sup> C<sup><a href="#three">3</a></sup> D<sup><a href="#four">4</a></sup></p>
            <div class="footnote-definition" id="one"><sup class="footnote-definition-label">1</sup><p>Set above the line.</p></div>
            <div class="footnote"><p><sup>[<a id="two" href="#b">2</a>] </sup>Set in brackets.</p></div>
            <p id="three"><sup>14</sup>C is an isotope.</p>
            <p id="four">4 of 12 people replied.</p>"##,
    );
    assert_eq!(
        md,
        "A[^1] B[^2] C[^3] D[^4]\n\n[^1]: Set above the line.\n[^2]: Set in brackets.\n[^3]: ^14C is an isotope.\n[^4]: 4 of 12 people replied."
    );
}

#[test]
fn a_page_mark_is_left_out_but_not_the_text_it_is_wrapped_around() {
    let marks = markdown(
        r#"<p>One <span epub:type="pagebreak" id="p12">12</span>sentence.</p><div role="doc-pagebreak">Page 13</div><p>Another.</p>"#,
    );
    assert_eq!(marks, "One sentence.\n\nAnother.");
    let chapter = markdown(
        r#"<section><div epub:type="pagebreak"><h1>Opening</h1><p>The first words of a chapter.</p></div></section>"#,
    );
    assert_eq!(chapter, "# Opening\n\nThe first words of a chapter.");
}

#[test]
fn a_sign_set_as_code_is_read_although_it_links_elsewhere() {
    let md = markdown(
        r##"<h2 id="never">Never <a href="#never">¶</a></h2><p>It has type <a href="never.md"><code>!</code></a>.</p>"##,
    );
    assert_eq!(md, "## Never\n\nIt has type `!`.");
}

#[test]
fn a_docbook_entry_bracketed_by_navigation_is_content_not_the_site_shell() {
    let doc = r#"<div class="navheader"><table><tr><td>Back</td></tr></table></div>
        <div class="refentry"><h2>Command</h2><pre>command --help</pre><p>What it does.</p></div>
        <div class="navfooter"><p>Next</p></div>"#;
    let page = format!("<p>Versions</p><div>{doc}</div><p>Send feedback.</p>");
    let md = markdown(&page);
    assert_eq!(
        md,
        "## Command\n\n```\ncommand --help\n```\n\nWhat it does."
    );
    let two = format!("<p>Both references</p><div>{doc}</div><div>{doc}</div>");
    assert!(markdown(&two).contains("Both references"));
    let article = markdown(r#"<p>First</p><div class="refentry"><p>Second</p></div>"#);
    assert_eq!(article, "First\n\nSecond");
}

#[test]
fn skip_radio_menus_and_sign_in_controls_but_keep_disclosures_and_links() {
    let s = r#"<main><details><summary>Language</summary>
    <a role="menuitemradio" href="?lang=all">Any</a></details>
    <article><h2>Star</h2><a class="btn" rel="nofollow" href="/auth?return_to=/a">Sign in</a>
    <details><summary>Example</summary><p>Keep the explanation.</p></details>
    <a rel="nofollow" class="button" href="https://example.org/paper">Read</a></article></main>"#;
    let md = markdown(s);
    assert_eq!(
        md,
        "## Star\n\nExample\n\nKeep the explanation.\n\n[Read](https://example.org/paper)"
    );
}

#[test]
fn canonical_url_resolves_card_and_prose_links_without_fetching() {
    let md = markdown(
        r#"<link rel="canonical" href="https://example.org/docs/setup/"><main><a href="/tools/"><div><h3>Tools</h3></div><p>Choose an option.</p></a><p>Read <a href="../guide/">more</a>. <a href="file:other">Local</a></p></main>"#,
    );
    assert_eq!(
        md,
        "### [Tools](https://example.org/tools/)\n\nChoose an option.\n\nRead [more](https://example.org/docs/guide/). Local"
    );
}

#[test]
fn an_address_broken_over_two_lines_is_written_on_one() {
    let md = markdown(
        "<p>Read <a href=\"https://example.org/list?\nof=<all>&amp;by=(age)\">it</a>.</p>",
    );
    assert_eq!(
        md,
        "Read [it](https://example.org/list?of=%3Call%3E&by=%28age%29)."
    );
}

#[test]
fn fragments_resolve_to_headings_without_rewriting_code_or_missing_targets() {
    let md = markdown(
        r##"<p>See <a href="#s">next</a> or <a href="#gone">unknown</a>.</p><h2 id="s">How it works</h2><pre>&lt;a href="#s"&gt;</pre>"##,
    );
    assert_eq!(
        md,
        "See [next](#how-it-works) or unknown.\n\n## How it works\n\n```\n<a href=\"#s\">\n```"
    );
}

#[test]
fn a_web_page_keeps_its_main_content() {
    let md = markdown(
        r##"<html><body><nav><h2>Shortcuts</h2></nav><header><p>Site banner</p></header>
            <div role="main"><h1>Classes<a class="headerlink" href="#classes">¶</a></h1>
            <h2 id="s"><a href="#s">Scopes and <em>Namespaces</em></a></h2>
            <p>See the <a href="tutorial.html#x">tutorial</a> or <a href="https://docs.python.org/">https://docs.python.org/</a> and <a href="https://example.com/a b">this page</a>.</p>
            <p hidden>secret</p><script>alert(1)</script></div>
            <footer><p>Copyright</p></footer></body></html>"##,
    );
    assert_eq!(
        md,
        "# Classes\n\n## Scopes and Namespaces\n\nSee the tutorial or https://docs.python.org/ and [this page](https://example.com/a%20b)."
    );
}

#[test]
fn a_title_set_in_the_page_header_is_kept() {
    let pandoc = markdown(
        r#"<html><head><title>My Paper</title></head><body><header id="title-block-header"><h1 class="title">My Paper</h1><p class="author">Jane Roe</p></header><h1>Intro</h1><p>Text.</p></body></html>"#,
    );
    assert_eq!(pandoc, "# My Paper\n\nJane Roe\n\n# Intro\n\nText.");
    let beside_main = markdown(
        "<body><header><nav><a href=\"/\">Home</a></nav><h1>The Post</h1><ul><li>Menu</li></ul></header><main><p>Text.</p></main></body>",
    );
    assert_eq!(beside_main, "# The Post\n\nText.");
}

#[test]
fn a_site_name_in_the_page_header_is_not_the_title() {
    let md = markdown(
        "<html><head><title>The Post - My Site</title></head><body><header><h1>My Site</h1><p>Tagline</p></header><main><h1>The Post</h1><p>Text.</p></main></body></html>",
    );
    assert_eq!(md, "# The Post\n\nText.");
    let linked = markdown(
        "<body><header><h1><a href=\"/\">My Site</a></h1><nav>Menu</nav></header><main><h2>News</h2><p>Text.</p></main></body>",
    );
    assert_eq!(linked, "## News\n\nText.");
}

#[test]
fn a_fraction_in_a_page_is_not_read_as_one_number() {
    assert_eq!(
        markdown("<p>Use <math><mfrac><mn>1</mn><mn>2</mn></mfrac></math> cup.</p>"),
        r"Use $\frac{1}{2}$ cup."
    );
}

#[test]
fn a_page_that_is_not_utf8_keeps_its_accents() {
    let dir = std::env::temp_dir().join(format!("tp_html_charset_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let western = dir.join("antiga.html");
    let wide = dir.join("wide.bin");
    fs::write(
        &western,
        b"<html><body><p>Programa\xe7\xe3o b\xe1sica</p></body></html>",
    )
    .unwrap();
    let units = "\u{feff}<html><body><p>Ação</p></body></html>".encode_utf16();
    fs::write(&wide, units.flat_map(u16::to_le_bytes).collect::<Vec<u8>>()).unwrap();
    let convert = |path: &Path| {
        let output = dir.join("out.md");
        convert_html_to_markdown(path.to_str().unwrap(), output.to_str().unwrap(), false)
    };
    let found = (
        convert(&western),
        convert(&wide),
        file_looks_like_html(wide.to_str().unwrap()),
    );
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(found.0.unwrap(), "Programação básica");
    assert_eq!(found.1.unwrap(), "Ação");
    assert!(found.2);
}

#[test]
fn text_that_looks_like_markup_is_escaped_only_where_needed() {
    let md = markdown(
        "<p>2024. A year</p><p># not a heading, *not emphasis*, snake_case, 2 * 3, Vec&lt;T&gt;, `tick`</p><p>-</p>",
    );
    assert_eq!(
        md,
        "2024\\. A year\n\n\\# not a heading, \\*not emphasis\\*, snake_case, 2 * 3, Vec\\<T>, \\`tick\\`\n\n\\-"
    );
}

#[test]
fn line_breaks_definitions_quotes_and_rules() {
    let md = markdown(
        "<p>first<br/>- second</p><dl><dt>HTTP</dt><dd>A protocol.</dd><dt>main.rs</dt><dd><pre>fn main() {}</pre></dd></dl><blockquote><p>Quoted</p><p>twice</p></blockquote><hr/><p>x<sup>2</sup></p>",
    );
    assert_eq!(
        md,
        "first\n\\- second\n\nHTTP\n: A protocol.\n\nmain.rs\n\n```\nfn main() {}\n```\n\n> Quoted\n>\n> twice\n\n---\n\nx^2"
    );
}

#[test]
fn images_outside_the_page_folder_are_never_copied() {
    let top = std::env::temp_dir().join(format!("tp_html_outside_{}", std::process::id()));
    let dir = top.join("site");
    fs::create_dir_all(&dir).unwrap();
    fs::write(top.join("secret.png"), b"secret").unwrap();
    fs::write(dir.join("inside.png"), b"png").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(top.join("secret.png"), dir.join("link.png")).unwrap();
    let absolute = top.join("secret.png");
    let input = dir.join("page.html");
    fs::write(
            &input,
            format!(
                r#"<p><img src="../secret.png" alt="Up"><img src="{}" alt="Absolute"><img src="link.png" alt="Link"><img src="inside.png" alt="Here"></p>"#,
                absolute.to_string_lossy().replace('\\', "/")
            ),
        )
        .unwrap();
    let output = dir.join("page.md");
    convert_html_to_markdown(input.to_str().unwrap(), output.to_str().unwrap(), true).unwrap();
    let mut copied: Vec<String> = fs::read_dir(dir.join("page_assets"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    copied.sort();
    let _ = fs::remove_dir_all(&top);
    assert_eq!(copied, vec!["001_inside.png"]);
}

#[test]
fn exporting_again_keeps_files_the_program_did_not_write() {
    let dir = std::env::temp_dir().join(format!("tp_html_keep_{}", std::process::id()));
    fs::create_dir_all(dir.join("page_assets")).unwrap();
    fs::write(dir.join("page_assets").join("notes.txt"), b"mine").unwrap();
    fs::write(dir.join("page_assets").join("007_old.png"), b"old").unwrap();
    fs::write(dir.join("page_assets").join("001_notes.txt"), b"mine").unwrap();
    fs::write(dir.join("fig.png"), b"png").unwrap();
    let input = dir.join("page.html");
    fs::write(&input, r#"<p>See <img src="fig.png" alt="Fig"></p>"#).unwrap();
    let output = dir.join("page.md");
    convert_html_to_markdown(input.to_str().unwrap(), output.to_str().unwrap(), true).unwrap();
    let assets = dir.join("page_assets");
    let kept = assets.join("notes.txt").exists();
    assert_eq!(fs::read(assets.join("007_old.png")).unwrap(), b"old");
    assert_eq!(fs::read(assets.join("001_notes.txt")).unwrap(), b"mine");
    let fresh = assets.join("001_fig.png").exists();
    let _ = fs::remove_dir_all(&dir);
    assert!(kept && fresh);
}

#[test]
fn exported_image_links_encode_the_real_output_folder() {
    let dir = std::env::temp_dir().join(format!("tp_html_names_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("fig.png"), b"pixels").unwrap();
    let input = dir.join("page.html");
    fs::write(&input, r#"<p>See <img src="fig.png" alt="Fig"></p>"#).unwrap();
    let output = dir.join("A #1 (25%).md");
    let md =
        convert_html_to_markdown(input.to_str().unwrap(), output.to_str().unwrap(), true).unwrap();
    assert!(dir.join("A #1 (25%)_assets/001_fig.png").exists());
    fs::remove_dir_all(dir).unwrap();
    assert_eq!(md, "See ![Fig](A%20%231%20%2825%25%29_assets/001_fig.png)");
}

#[test]
fn images_are_saved_beside_the_markdown_when_asked() {
    let dir = std::env::temp_dir().join(format!("tp_html_images_{}", std::process::id()));
    fs::create_dir_all(dir.join("img")).unwrap();
    fs::write(dir.join("img").join("fig 1.png"), b"png").unwrap();
    let input = dir.join("page.html");
    fs::write(
        &input,
        r#"<p>Look: <img src="img/fig%201.png" alt="A [chart]"></p>"#,
    )
    .unwrap();
    let output = dir.join("page.md");
    let md =
        convert_html_to_markdown(input.to_str().unwrap(), output.to_str().unwrap(), true).unwrap();
    let without =
        convert_html_to_markdown(input.to_str().unwrap(), output.to_str().unwrap(), false).unwrap();
    let saved = dir.join("page_assets").join("001_fig_1.png").exists();
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(md, "Look: ![A chart](page_assets/001_fig_1.png)");
    assert_eq!(without, "Look: ![A chart](img/fig%201.png)");
    assert!(saved);
}

#[test]
fn a_picture_that_only_makes_room_is_not_saved() {
    let dir = std::env::temp_dir().join(format!("tp_html_spacers_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("dot.gif"), b"GIF89a\x01\0\x01\0\0\0\0").unwrap();
    for (name, width, height) in [("rule.png", 300, 1), ("figure.png", 30, 20)] {
        image::GrayImage::new(width, height)
            .save(dir.join(name))
            .unwrap();
    }
    let input = dir.join("page.html");
    fs::write(
        &input,
        r#"<p>One<img src="dot.gif">two</p><img src="rule.png"><img src="figure.png">"#,
    )
    .unwrap();
    let output = dir.join("page.md");
    let md =
        convert_html_to_markdown(input.to_str().unwrap(), output.to_str().unwrap(), true).unwrap();
    let saved = fs::read_dir(dir.join("page_assets")).unwrap().count();
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(md, "Onetwo\n\n![](page_assets/001_figure.png)");
    assert_eq!(saved, 1);
}

#[test]
fn detects_html_by_extension_and_content() {
    let dir = std::env::temp_dir().join(format!("tp_html_detect_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let named = dir.join("page.HTM");
    let sniffed = dir.join("page.bin");
    let other = dir.join("notes.txt");
    fs::write(&named, "x").unwrap();
    fs::write(&sniffed, "<!DOCTYPE html><html></html>").unwrap();
    fs::write(&other, "plain text").unwrap();
    let found = [&named, &sniffed, &other].map(|path| file_looks_like_html(path.to_str().unwrap()));
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(found, [true, true, false]);
}
