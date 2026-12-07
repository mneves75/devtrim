//! No hosted job builds the Desktop companion: it is an excluded workspace on
//! a Git dependency. Its own test that no screen draws a hostile name raw
//! (`no_screen_draws_a_hostile_name_raw` in `desktop/src/main.rs`) therefore
//! runs only on a maintainer's machine. This one reads the views' source, so
//! the root test gate still fails when a text element bypasses the escape.

#![allow(clippy::panic, reason = "test assertions fail by panicking")]

const VIEWS: &str = include_str!("../desktop/src/views.rs");

/// The engine's path as the views spell it, in two parts: the planted-violation
/// runner refuses a test file that names the crate path, which is how it knows
/// no integration test links the library it rebuilds.
const ENGINE: &str = concat!("devtrim", "::engine::");

/// The toolkit lays text out with bidirectional reordering and breaks at a
/// newline, so a scanned name drawn raw can show a confirmation row other than
/// the target it stands for. The views shadow the toolkit's `text` with one
/// that escapes first; importing the raw one, or calling it by path, would put
/// a name on screen unescaped.
#[test]
fn desktop_views_draw_text_only_through_the_escape() {
    let Some((import, _)) = VIEWS
        .split_once("use rune::{")
        .and_then(|(_, rest)| rest.split_once("};"))
    else {
        panic!("views.rs must import from rune in one braced list");
    };
    assert!(
        import
            .split(|character: char| !(character.is_alphanumeric() || character == '_'))
            .all(|name| name != "text"),
        "views.rs must not import rune's raw `text`: {import}"
    );

    let lines = format!("rune::text({ENGINE}display_block(");
    let unescaped: Vec<&str> = VIEWS
        .lines()
        .filter(|line| line.contains("rune::text("))
        .filter(|line| !line.contains("rune::text(shown(") && !line.contains(&lines))
        .collect();
    assert!(
        unescaped.is_empty(),
        "PV desktop/escape-text: text drawn without the escape: {unescaped:?}"
    );

    let escape = format!("fn shown(value: &str) -> String {{\n    {ENGINE}display_text(value)\n}}");
    assert!(
        VIEWS.contains(&escape),
        "PV desktop/escape-shown: `shown` must be the engine's escape and nothing else"
    );
}
