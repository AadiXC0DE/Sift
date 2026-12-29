//! Prepares real mail for `scripts/mail-render-check.mjs`, which compares how
//! it looks before and after Sift has cleaned it. Not part of a normal run:
//!
//! `SIFT_MAIL_IN=<folder of .html> SIFT_MAIL_OUT=<empty folder> cargo test --test render_corpus -- --ignored`

use std::path::{Path, PathBuf};

fn html_files(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            html_files(&path, found);
        } else if path.extension().is_some_and(|e| e == "html") {
            found.push(path);
        }
    }
}

#[test]
#[ignore = "needs a folder of mail"]
fn prepare_mail_for_the_look_of_it() {
    let folder =
        |name: &str| PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name}")));
    let (from, to) = (folder("SIFT_MAIL_IN"), folder("SIFT_MAIL_OUT"));
    // With SIFT_MAIL_BLOCKED=1 as it looks before pictures are allowed.
    let images = std::env::var_os("SIFT_MAIL_BLOCKED").is_none();
    let mut files = vec![];
    html_files(&from, &mut files);
    for file in files {
        let raw = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned();
        let clean = sift::render::message_html("a/m", Some(&raw), None).unwrap();
        let (html, _) = sift::render::policy::apply(&clean.html, images, true);
        let out = to.join(file.strip_prefix(&from).unwrap());
        std::fs::create_dir_all(out.parent().unwrap()).unwrap();
        std::fs::write(out, html).unwrap();
    }
}
