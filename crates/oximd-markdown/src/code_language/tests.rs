use super::*;

fn detect(code: &str) -> Option<&'static str> {
    detect_code_language(code.lines()).map(CodeLanguage::tag)
}

#[test]
fn repeated_punctuation_and_calls_do_not_identify_a_language() {
    for body in [
        "====================\nWARNING: DATA RACE\n  main.run()\n====================",
        "if (user === other) { return a !== b; }",
        "items.append(a);\nitems.append(b);\nitems.append(c);",
        "function render() {\n    display();\n}",
        "Save now![/notice]",
    ] {
        assert_eq!(detect(body), None, "{body}");
        let wrapped = format!("```\n{body}\n```");
        assert_eq!(label_code_fences(&wrapped), wrapped);
    }
}

#[test]
fn shared_type_names_do_not_identify_csharp_or_typescript() {
    assert_eq!(detect("std::string name;"), Some("cpp"));
    assert_eq!(
        detect("struct Row {\n  string name;\n  int count;\n};"),
        None
    );
    assert_eq!(detect("float x;\nbool ok;"), None);
    assert_eq!(detect("let size: number = 1;"), Some("typescript"));
    assert_eq!(detect("let key!: string"), Some("typescript"));
    assert_eq!(detect("const label: string = 'x';"), Some("typescript"));
}

#[test]
fn symbolic_calls_and_output_are_not_macros_or_shell_scripts() {
    assert_eq!(detect("(set-first! (tail x) y)"), None);
    assert_eq!(detect("(assert! (valid x))"), None);
    assert_eq!(detect("(perform action)\ndone"), None);
    assert_eq!(
        detect("while read line; do\n  echo $line\ndone"),
        Some("bash")
    );
}

#[test]
fn comments_and_name_prefixes_are_not_type_declarations() {
    assert_eq!(
        detect("// rate as number of events\nfunc Rate() int"),
        Some("go")
    );
    assert_eq!(
        detect("for {\n  intVal := values[0]\n  intList = intList[1:]\n}"),
        Some("go")
    );
    assert_eq!(
        detect("<script type=\"module\">\nvar x = 1;\n</script>"),
        Some("html")
    );
    let book = "```\nSystem.out.println(1);\n```\n".repeat(3)
        + "```\n1 void release() {\n2   free_buffer();\n3 }\n```";
    assert!(label_code_fences(&book).contains("```\n1 void release()"));
}

#[test]
fn the_outer_language_is_checked_after_removing_a_line_number_gutter() {
    let code = "1 <?php\n2 namespace Tools;\n3\n4 public function run() {\n5 $this->save();\n6 }";
    assert_eq!(detect(code), Some("php"));
    assert_eq!(
        detect("9\n10 <?xml version=\"1.0\"?>\n11 <root/>"),
        Some("xml")
    );
    assert_eq!(detect("1 $ cargo run\n2 fn main() {}"), Some("bash"));
    assert_eq!(detect("1 $ cargo run\n81 rows"), None);
    let md = format!("```\n{code}\n```");
    assert_eq!(label_code_fences(&md), md.replacen("```", "```php", 1));
}

#[test]
fn html_survives_an_embedded_script_on_the_same_or_later_lines() {
    for code in [
        "<p>Hello</p>\n<script>\nlet el = document.body;\nconsole.log(el);\n</script>",
        "<input type=\"text\">\n<script>console.log(document.body)</script>",
        "<button id=\"b\">Run</button>\n<script>console.log(document.body)</script>",
        "10 <div class=\"main\">Text</div>\n11 <script>console.log(document.body)</script>",
    ] {
        assert_eq!(detect(code), Some("html"), "{code}");
    }
    assert_eq!(
        detect("const el = '<p>test</p>';\nconsole.log(el);"),
        Some("javascript")
    );
}

#[test]
fn consecutive_line_numbers_are_not_part_of_the_syntax() {
    assert_eq!(
        detect("7 SELECT field\n8 FROM data\n9 WHERE amount > 5"),
        Some("sql")
    );
    assert_eq!(detect("7 SELECT field\n41 rows"), None);
    assert_eq!(
        detect("8 class Derived : public Base {\n9 public:\n10 void run();\n11 };"),
        Some("cpp")
    );
    assert_eq!(
        detect("read:\n    for {\n        n := next()\n    }"),
        Some("go")
    );
}

#[test]
fn distinctive_syntax_survives_embedded_or_repeated_fragments() {
    assert_eq!(
        detect("<?php\nfunction one() {}\nfunction two() {}\n<div>first</div>\n<div>second</div>"),
        Some("php")
    );
    assert_eq!(
        detect("function save($obj) {\n    $obj->write();\n}"),
        Some("php")
    );
    assert_eq!(
        detect(
            "CREATE TABLE events (\n  id INTEGER NOT NULL,\n  code INTEGER NOT NULL,\n  label TEXT NOT NULL\n);"
        ),
        Some("sql")
    );
    assert_eq!(detect("{\n  \"a\": 1,\n  \"b\": 2\n}"), Some("json"));
    assert_eq!(detect("log![42];"), Some("rust"));
    assert_eq!(
        detect("if (a === b) { console.log(a); }"),
        Some("javascript")
    );
}

#[test]
fn distinctive_blocks_are_recognised_on_their_own() {
    assert_eq!(
        detect("fn main() {\n    println!(\"hi\");\n}"),
        Some("rust")
    );
    assert_eq!(
        detect("for item in items:\n    print(item)"),
        Some("python")
    );
    assert_eq!(
        detect("func main() {\n\tfmt.Println(\"hi\")\n}"),
        Some("go")
    );
    assert_eq!(detect("$ cargo run --release"), Some("bash"));
    assert_eq!(
        detect("[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\""),
        Some("toml")
    );
    assert_eq!(detect("SELECT name FROM users WHERE id = 1;"), Some("sql"));
}

#[test]
fn a_block_that_opens_with_a_shell_prompt_is_a_shell_session() {
    for session in [
        "$ wfuzz -z list,GET-HEAD-POST -X FUZZ http://testsite.com/api/\nv2/account",
        "$ go list -json hash\n{\n    \"Dir\": \"/home/go/src/hash\",\n    \"Name\": \"hash\"\n}",
        "\u{2776} $ ./run --fast\nlet x = 1;\nfn main() {}",
    ] {
        assert_eq!(detect(session), Some("bash"), "{session}");
    }
    let book = "```\nfn main() {\n    println!(\"hi\");\n}\n```\n\n".repeat(MIN_PRIOR_BLOCKS)
        + "```\n$ rustup override set nightly\n```";
    assert!(label_code_fences(&book).ends_with("```bash\n$ rustup override set nightly\n```"));
}

#[test]
fn csharp_and_java_are_told_apart() {
    let csharp = "using System;\n\npublic class Person\n{\n    public string Name { get; init; }\n    public override string ToString() => $\"{Name}\";\n}";
    assert_eq!(detect(csharp), Some("csharp"));
    let doc_comment = "/// <summary>\n/// Starts the timer.\n/// </summary>\ninternal static void Start()\n{\n    var timer = new Timer();\n}";
    assert_eq!(detect(doc_comment), Some("csharp"));
    let java = "import java.util.List;\n\npublic class Person {\n    private final String name;\n    @Override\n    public String toString() { return name; }\n}";
    assert_eq!(detect(java), Some("java"));
    let java_interface =
        "public interface Quote {\n    String getSymbol();\n    boolean isHigh();\n}";
    assert_eq!(detect(java_interface), Some("java"));
    let timing =
        "long then = System.currentTimeMillis();\nfor (int i = 0; i < n; i++) {\n    run(i);\n}";
    assert_eq!(detect(timing), Some("java"));
    let subclass = "public class Frame2 extends Frame\n        implements Listener\n{\n    ...\n}";
    assert_eq!(detect(subclass), Some("java"));
    let loop_body = "foreach (var item in items)\n{\n    Console.WriteLine(item);\n}";
    assert_eq!(detect(loop_body), Some("csharp"));
}

#[test]
fn match_arms_are_not_arrow_functions() {
    let code = "match value {\n    Some(v) => v,\n    None => 0,\n}";
    assert_eq!(detect(code), Some("rust"));
    assert_eq!(detect("const double = (x) => x * 2;"), Some("javascript"));
}

#[test]
fn a_php_object_is_not_a_c_pointer_or_shell_prompt() {
    assert_eq!(
        detect("if ($cart->empty()) {\n    $cart->reset();\n}"),
        Some("php")
    );
    assert_eq!(
        detect("<?php\nforeach ($items as $item) { echo $item; }"),
        Some("php")
    );
    assert_eq!(
        detect("struct node *next = node->next;\nfree(node);"),
        Some("c")
    );
    assert_eq!(detect("$ echo $HOME"), Some("bash"));
}

#[test]
fn dialects_need_a_signal_of_their_own() {
    assert_eq!(
        detect("#include <stdio.h>\nint main(void) {\n    printf(\"hi\");\n}"),
        Some("c")
    );
    assert_eq!(
        detect("#include <iostream>\nstd::cout << x << std::endl;"),
        Some("cpp")
    );
    assert_eq!(
        detect("function add(a, b) {\n  return a + b;\n}"),
        Some("javascript")
    );
    assert_eq!(
        detect("function add(a: number, b: number): number {\n  return a + b;\n}"),
        Some("typescript")
    );
}

#[test]
fn rust_type_aliases_and_python_walrus_stay_in_their_language() {
    assert_eq!(
        detect("impl Iterator for Words {\n    type Item = String;\n}"),
        Some("rust")
    );
    assert_eq!(
        detect("if (count := len(items)) >= 2:\n    pieces = slice(count)"),
        Some("python")
    );
}

#[test]
fn short_snippets_follow_the_document_language() {
    let markdown = [
        "```",
        "fn one() {}",
        "```",
        "",
        "```",
        "fn two() -> u32 {\n    2\n}",
        "```",
        "",
        "```",
        "use std::fmt;",
        "```",
        "",
        "```",
        "let total = 5;",
        "```",
    ]
    .join("\n");
    let labeled = label_code_fences(&markdown);
    assert_eq!(labeled.matches("```rust").count(), 4, "{labeled}");
}

#[test]
fn paired_outer_tags_enclose_mixed_examples_not_a_python_file() {
    let sample = "<problem>\nDescribe the procedure.\n</problem>\n<example>\nfrom math import pi\ndef area(r):\n    return pi*r*r\n</example>";
    assert_eq!(detect_code_language(sample.lines()), None);
    let source = "from math import pi\ndef area(r):\n    return pi*r*r";
    assert_eq!(detect_code_language(source.lines()), Some(Python));
}

#[test]
fn program_output_and_foreign_tags_are_left_alone() {
    let markdown = "```\nHello, world!\n```\n\n```kotlin\nfun main() = println(\"x\")\n```";
    assert_eq!(label_code_fences(markdown), markdown);
}

#[test]
fn a_wrong_heuristic_tag_is_replaced() {
    let markdown = "```cpp\nlet mut names = Vec::new();\nnames.push(\"a\");\n```";
    assert!(label_code_fences(markdown).starts_with("```rust\n"));
}

#[test]
fn only_the_tag_bytes_change() {
    let markdown = "préface\r\n  ````  \r\nfn run() {}\r\n```\r\n  ````\r\n\r\n```  cpp \r\nfn end() {}\r\n```";
    let expected = markdown
        .replacen("````", "````rust", 1)
        .replace("cpp", "rust");
    assert_eq!(label_code_fences(markdown), expected);
    let broken = format!("{markdown}\n```\nfn half()");
    assert_eq!(label_code_fences(&broken), broken);
}

#[test]
fn fences_that_do_not_pair_up_are_left_alone() {
    let markdown = "```\nfn a() {}\n```python\nprint(1)\n```";
    assert_eq!(label_code_fences(markdown), markdown);
}
