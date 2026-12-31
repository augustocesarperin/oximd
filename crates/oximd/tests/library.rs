use std::fs;
use std::path::Path;
use std::process::{Command, Output};

#[test]
fn a_folder_is_searched_read_and_quoted_from_the_command_line() {
    let dir = std::env::temp_dir().join(format!("oximd-library-{}", std::process::id()));
    let books = dir.join("books");
    fs::create_dir_all(books.join("saws_assets")).unwrap();
    fs::write(books.join("saws_assets/tooth.png"), "drawing").unwrap();
    let saws = books.join("saws.md");
    let text = "# Saws\n\nIntro.\n\n## Teeth\n\nFile *all* teeth.\n\n![](saws_assets/tooth.png)\n";
    fs::write(&saws, text).unwrap();
    let program = Path::new(env!("CARGO_BIN_EXE_oximd"));
    let run_with_path = |folder: &Path, input: &Path, args: &[&str]| {
        let mut program = Command::new(program);
        program.env("PATH", folder);
        program.env("OXIMD_CACHE_DIR", dir.join("cache"));
        program.arg(input).args(args).output().unwrap()
    };
    let run = |input: &Path, args: &[&str]| run_with_path(&dir, input, args);
    let text_of = |output: &Output| String::from_utf8_lossy(&output.stdout).into_owned();

    let found = run(&books, &["--search", "teeth"]);
    let place = format!("1. {}, line 5: Saws > Teeth", saws.display());
    assert!(text_of(&found).contains(&place), "{found:?}");
    let part = run(&saws, &["--read", "line 5"]);
    let picture = books.join("saws_assets/tooth.png");
    let named = format!("File *all* teeth.\n\n![]({})\n", picture.display());
    assert!(text_of(&part).ends_with(&named), "{part:?}");
    assert!(text_of(&run(&saws, &["--read"])).contains("# Saws\n\nIntro."));

    let right = run(&books, &["--quote", "File all teeth"]);
    assert!(right.status.success());
    assert!(
        text_of(&right).starts_with("Word for word in "),
        "{right:?}"
    );
    let wrong = run(&books, &["--quote", "File no teeth"]);
    assert_eq!(wrong.status.code(), Some(1));
    assert!(
        text_of(&wrong).starts_with("Not word for word."),
        "{wrong:?}"
    );
    let skill = dir.join("skills/library");
    let written = run(&books, &["--skill", &skill.to_string_lossy()]);
    assert!(
        text_of(&written).contains("a skill for 1 text."),
        "{written:?}"
    );
    let guide = || fs::read_to_string(skill.join("SKILL.md")).unwrap();
    let for_a_shell = |path: &Path| path.to_string_lossy().replace('\\', "/");
    let place = for_a_shell(program);
    let search = format!(" \"{}\" --search \"write skew\"`", for_a_shell(&books));
    assert!(
        guide().contains(&format!("`{place}{search}")),
        "{}",
        guide()
    );
    let folder = program.parent().unwrap();
    run_with_path(folder, &books, &["--skill", &skill.to_string_lossy()]);
    assert!(guide().contains(&format!("`oximd{search}")), "{}", guide());

    let missing = run(&books.join("glue.md"), &["--search", "teeth"]);
    let message = String::from_utf8_lossy(&missing.stderr).into_owned();
    assert!(
        message.contains("glue.md") && !missing.status.success(),
        "{message}"
    );
    fs::remove_dir_all(&dir).unwrap();
}
