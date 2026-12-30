//! Properties distilled from devtrim's fixed bugs (`docs/bug-properties.md`).
//!
//! Generated inputs exercise pure logic. See the inventory for historical
//! counterexamples and the separate filesystem, process and race checks.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use proptest::prelude::*;
use proptest::test_runner::{Config as ProptestConfig, RngSeed};
use ratatui::style::Style;
use ratatui::text::Span;
use unicode_normalization::UnicodeNormalization;

use crate::liveness::Held;
use crate::report::{Action, Finding};

/// The graphemes the renderer draws for `text`, as ratatui splits them.
fn graphemes(text: &str) -> Vec<String> {
    Span::raw(text)
        .styled_graphemes(Style::default())
        .map(|grapheme| grapheme.symbol.to_string())
        .collect()
}

/// The columns the renderer gives `text`, measured grapheme by grapheme.
fn columns(text: &str) -> usize {
    graphemes(text)
        .into_iter()
        .map(|grapheme| Span::raw(grapheme.as_str()).width())
        .sum()
}

/// Pieces a detail-pane path is made of: ASCII, a space, double-width and
/// combining characters, flags, skin tones, a selector, a joined sequence and
/// a control character the renderer skips.
const WRAP_PIECES: &[&str] = &[
    "a",
    "b",
    " ",
    " ",
    "/",
    "日",
    "é",
    "e\u{301}",
    "🇧🇷",
    "👍🏽",
    "☺\u{FE0F}",
    "👨\u{200D}👩",
    "\u{7}",
];

fn wrap_text() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(WRAP_PIECES), 0..40)
        .prop_map(|pieces| pieces.concat())
}

/// `pmset -g therm`'s three notes; only the last speaks for the CPU.
const THERMAL_NOTE: &str = "Note: No thermal warning level has been recorded";
const PERFORMANCE_NOTE: &str = "Note: No performance warning level has been recorded";
const CPU_NOTE: &str = "Note: No CPU power status has been recorded";

#[derive(Debug, Clone)]
struct Interface {
    mac: bool,
    ibytes: u64,
    obytes: u64,
    aliases: usize,
}

#[derive(Debug, Clone, Copy)]
enum RowDamage {
    None,
    /// A link row left 9 fields wide.
    Narrow(usize),
    /// A link row grown to 12 fields, its `<Link#N>` still third.
    Wide(usize),
    /// A link row whose `Ibytes` is not a number.
    Garbage(usize),
}

fn byte_count() -> impl Strategy<Value = u64> {
    prop_oneof![
        3 => 0u64..1_000_000_000_000,
        1 => (u64::MAX - 1_000_000)..=u64::MAX,
    ]
}

fn interface() -> impl Strategy<Value = Interface> {
    (any::<bool>(), byte_count(), byte_count(), 0usize..3).prop_map(
        |(mac, ibytes, obytes, aliases)| Interface {
            mac,
            ibytes,
            obytes,
            aliases,
        },
    )
}

fn row_damage() -> impl Strategy<Value = RowDamage> {
    prop_oneof![
        3 => Just(RowDamage::None),
        1 => any::<usize>().prop_map(RowDamage::Narrow),
        1 => any::<usize>().prop_map(RowDamage::Wide),
        1 => any::<usize>().prop_map(RowDamage::Garbage),
    ]
}

/// `netstat -ib` as macOS prints it: one `<Link#N>` row per interface, 10
/// fields without a hardware address and 11 with one, then a row per
/// configured address repeating the same counters.
fn netstat_output(interfaces: &[Interface], damage: RowDamage) -> String {
    let mut output = String::from(
        "Name       Mtu   Network       Address            Ipkts Ierrs     Ibytes    Opkts Oerrs     Obytes  Coll\n",
    );
    for (index, interface) in interfaces.iter().enumerate() {
        let name = format!("en{index}");
        let mut fields = vec![name.clone(), "1500".into(), format!("<Link#{}>", index + 1)];
        if interface.mac {
            fields.push("a4:83:e7:11:22:33".into());
        }
        fields.extend([
            "10".to_string(),
            "0".into(),
            interface.ibytes.to_string(),
            "20".into(),
            "0".into(),
            interface.obytes.to_string(),
            "0".into(),
        ]);
        let hit = |at: usize| at % interfaces.len() == index;
        match damage {
            RowDamage::Narrow(at) if hit(at) => {
                fields.truncate(9);
            }
            RowDamage::Wide(at) if hit(at) => {
                while fields.len() < 12 {
                    fields.insert(3, "0".into());
                }
            }
            RowDamage::Garbage(at) if hit(at) => {
                let ibytes = fields.len() - 5;
                fields[ibytes] = "12x".into();
            }
            _ => {}
        }
        output.push_str(&fields.join(" "));
        output.push('\n');
        for alias in 0..interface.aliases {
            output.push_str(&format!(
                "{name} 1500 10.0.{index}/24 10.0.{index}.{alias} 10 - {} 20 - {} -\n",
                interface.ibytes, interface.obytes
            ));
        }
    }
    output
}

/// Where something a process holds lies, against the folder asked about.
#[derive(Debug, Clone)]
enum Place {
    /// In the folder, below it by these names; none is the folder itself.
    Inside(Vec<&'static str>),
    /// In a folder whose name begins with the whole of this one's.
    Beside(&'static str),
    Above,
    /// The kernel had no name for it.
    Unnamed {
        same_volume: bool,
    },
}

/// Names with what a text format has to escape, or could take for its own.
const HELD_NAMES: &[&str] = &[
    "Build",
    "a b",
    "\n",
    "\\n",
    "^J",
    "\u{7}",
    "(/dev/disk3s5)",
    "日é",
];

fn place() -> impl Strategy<Value = Place> {
    let name = || proptest::sample::select(HELD_NAMES);
    prop_oneof![
        4 => proptest::collection::vec(name(), 0..4).prop_map(Place::Inside),
        2 => name().prop_map(Place::Beside),
        1 => Just(Place::Above),
        1 => any::<bool>().prop_map(|same_volume| Place::Unnamed { same_volume }),
    ]
}

/// A Codex release version the installer publishes, and its core.
fn codex_version() -> impl Strategy<Value = (String, [u64; 3])> {
    let number = 0u64..100_000;
    let prerelease = prop_oneof![
        Just(String::new()),
        Just("-alpha".to_string()),
        Just("-beta".to_string()),
        (0u64..1000).prop_map(|n| format!("-alpha.{n}")),
        (0u64..1000).prop_map(|n| format!("-beta.{n}")),
        (0u64..1000, 0u64..1000).prop_map(|(n, m)| format!("-alpha.{n}.{m}")),
    ];
    (number.clone(), number.clone(), number, prerelease).prop_map(
        |(major, minor, patch, prerelease)| {
            (
                format!("{major}.{minor}.{patch}{prerelease}"),
                [major, minor, patch],
            )
        },
    )
}

#[derive(Debug, Clone, Copy)]
enum VersionDamage {
    /// A zero written before a number of the core.
    LeadingZero(usize),
    /// A dash with no prerelease after it.
    TrailingDash,
    /// A zero written before the prerelease number.
    PrereleaseLeadingZero,
    /// A core number left empty.
    EmptyPart(usize),
    /// A fourth core number.
    ExtraPart,
}

fn version_damage() -> impl Strategy<Value = VersionDamage> {
    prop_oneof![
        (0usize..3).prop_map(VersionDamage::LeadingZero),
        Just(VersionDamage::TrailingDash),
        Just(VersionDamage::PrereleaseLeadingZero),
        (0usize..3).prop_map(VersionDamage::EmptyPart),
        Just(VersionDamage::ExtraPart),
    ]
}

fn damage_version(version: &str, damage: VersionDamage) -> String {
    let (core, prerelease) = version.split_once('-').unwrap_or((version, ""));
    let mut parts: Vec<String> = core.split('.').map(String::from).collect();
    match damage {
        VersionDamage::LeadingZero(at) => parts[at].insert(0, '0'),
        VersionDamage::TrailingDash => return format!("{core}-"),
        VersionDamage::PrereleaseLeadingZero => {
            return format!("{core}-beta.0{}", prerelease.len() % 10);
        }
        VersionDamage::EmptyPart(at) => parts[at].clear(),
        VersionDamage::ExtraPart => parts.push("0".into()),
    }
    let core = parts.join(".");
    if prerelease.is_empty() {
        core
    } else {
        format!("{core}-{prerelease}")
    }
}

/// Size units `docker system df` prints, and their byte values.
const DOCKER_UNITS: &[(&str, u64)] = &[
    ("B", 1),
    ("kB", 1_000),
    ("MB", 1_000_000),
    ("GB", 1_000_000_000),
    ("TB", 1_000_000_000_000),
    ("KiB", 1 << 10),
    ("MiB", 1 << 20),
    ("GiB", 1 << 30),
    ("TiB", 1 << 40),
];

const KNOWN_DOCKER_UNITS: &[&str] = &[
    "b", "kb", "mb", "gb", "tb", "pb", "eb", "kib", "mib", "gib", "tib", "pib", "eib",
];

#[derive(Debug, Clone)]
enum ActionChoice {
    Trash,
    Shred,
    Command(String, Vec<String>),
    Info,
    None,
}

fn action_choice() -> impl Strategy<Value = ActionChoice> {
    prop_oneof![
        Just(ActionChoice::Trash),
        Just(ActionChoice::Shred),
        (
            "[a-z]{3,8}",
            proptest::collection::vec("[a-z0-9-]{1,8}", 0..4)
        )
            .prop_map(|(program, arguments)| ActionChoice::Command(program, arguments)),
        Just(ActionChoice::Info),
        Just(ActionChoice::None),
    ]
}

fn finding_spec() -> impl Strategy<Value = (bool, String, u64, u8, ActionChoice)> {
    (
        any::<bool>(),
        "[a-z0-9_-]{1,12}",
        0u64..1_000_000_000,
        1u8..=10,
        action_choice(),
    )
}

#[derive(Debug, Clone, Copy)]
enum RawPathDamage {
    InsertCurDir(usize),
    InsertParentDir(usize),
    DoubleSlash(usize),
    TrailingSlash,
    EmptyPath,
    BareRoot,
}

fn raw_path_damage() -> impl Strategy<Value = RawPathDamage> {
    prop_oneof![
        any::<usize>().prop_map(RawPathDamage::InsertCurDir),
        any::<usize>().prop_map(RawPathDamage::InsertParentDir),
        any::<usize>().prop_map(RawPathDamage::DoubleSlash),
        Just(RawPathDamage::TrailingSlash),
        Just(RawPathDamage::EmptyPath),
        Just(RawPathDamage::BareRoot),
    ]
}

const NORMAL_SEGMENTS: &[&str] = &[
    "a",
    "build",
    "target",
    "DerivedData",
    ".git",
    "a..b",
    "v1.0",
    "café",
];

#[derive(Debug, Clone)]
enum PathEntry {
    Absolute(&'static str),
    Relative(&'static str),
}

fn path_entry() -> impl Strategy<Value = PathEntry> {
    prop_oneof![
        proptest::sample::select(&[
            "/usr/bin",
            "/bin",
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/a b/tools",
        ])
        .prop_map(PathEntry::Absolute),
        proptest::sample::select(&[
            "",
            ".",
            "..",
            "bin",
            "./tools",
            "../bin",
            "node_modules/.bin",
        ])
        .prop_map(PathEntry::Relative),
    ]
}

const TERMINAL_SAFE_PIECES: &[&str] = &[
    "hello",
    " ",
    "world",
    "John's \"app\"",
    "/tmp/cache",
    "café",
    "cafe\u{301}",
    "日本語",
];

const TERMINAL_HOSTILE_PIECES: &[&str] = &[
    "\x00",
    "\x07",
    "\x08",
    "\t",
    "\n",
    "\r",
    "\x1b",
    "\x7f",
    "\u{0080}",
    "\u{009b}",
    "\u{009d}",
    "\u{009f}",
    "\x1b[2J",
    "\x1b[31m",
    "\x1b]8;;https://example.com\x07",
    "\u{009b}31m",
    "\u{061c}",
    "\u{200e}",
    "\u{200f}",
    "\u{202a}",
    "\u{202b}",
    "\u{202c}",
    "\u{202d}",
    "\u{202e}",
    "\u{2066}",
    "\u{2067}",
    "\u{2068}",
    "\u{2069}",
    "\u{034f}",
];

fn is_forbidden_terminal_char(character: char, allow_newline: bool) -> bool {
    if allow_newline && character == '\n' {
        return false;
    }
    character.is_control()
        || matches!(
            character,
            '\u{034f}'
                | '\u{061c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}

#[derive(Debug, Clone, Copy)]
enum BuilderNameDamage {
    Empty,
    TooLong,
    BadFirst(char),
    BadRest(char),
}

fn builder_name_damage() -> impl Strategy<Value = BuilderNameDamage> {
    prop_oneof![
        Just(BuilderNameDamage::Empty),
        Just(BuilderNameDamage::TooLong),
        proptest::sample::select(&['_', '.', '-', '/', ' ', 'é'])
            .prop_map(BuilderNameDamage::BadFirst),
        proptest::sample::select(&['/', ':', ' ', '\n', 'é', '\0'])
            .prop_map(BuilderNameDamage::BadRest),
    ]
}

const VOLUME_UNITS: &[(&str, u128)] = &[
    ("", 1),
    ("B", 1),
    ("b", 1),
    ("K", 1 << 10),
    ("k", 1 << 10),
    ("KiB", 1 << 10),
    ("kib", 1 << 10),
    ("KB", 1_000),
    ("kb", 1_000),
    ("M", 1 << 20),
    ("MiB", 1 << 20),
    ("MB", 1_000_000),
    ("G", 1 << 30),
    ("GiB", 1 << 30),
    ("GB", 1_000_000_000),
    ("T", 1 << 40),
    ("TiB", 1 << 40),
    ("TB", 1_000_000_000_000),
];

const KNOWN_VOLUME_UNITS: &[&str] = &[
    "", "b", "k", "kib", "kb", "m", "mib", "mb", "g", "gib", "gb", "t", "tib", "tb",
];

const PROTECT_WORDS: &[&str] = &[
    "Café", "Naïve", "Résumé", "Project", "Alpha", "Src", "Key", "Strasse",
];

fn toggle_protect_case(text: &str, mask: u64) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let bit = ((mask >> (index % 64)) & 1) == 1;
        if bit && index + 1 < chars.len() && chars[index] == 's' && chars[index + 1] == 's' {
            out.push('\u{00df}');
            index += 2;
            continue;
        }
        let character = chars[index];
        if bit {
            match character {
                's' | 'S' => out.push('\u{017f}'),
                'k' | 'K' => out.push('\u{212a}'),
                other if other.is_lowercase() => {
                    for upper in other.to_uppercase() {
                        out.push(upper);
                    }
                }
                other if other.is_uppercase() => {
                    for lower in other.to_lowercase() {
                        out.push(lower);
                    }
                }
                other => out.push(other),
            }
        } else {
            out.push(character);
        }
        index += 1;
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 256,
        failure_persistence: None,
        rng_seed: RngSeed::Fixed(0xB06_F1C5),
        ..ProptestConfig::default()
    })]

    /// The compact report must agree with a stable full ranking, including
    /// equal sizes and an omitted subtotal that reaches the integer limit.
    #[test]
    fn scan_highlights_match_full_ranking(
        sizes in prop::collection::vec(prop_oneof![0u64..8, Just(u64::MAX), any::<u64>()], 9..80)
    ) {
        let mut rows: Vec<_> = sizes.into_iter().enumerate().map(|(i, size)| {
            Finding::new(i.to_string(), None, size, "fixture", 1, Action::Info)
        }).collect();
        let (shown, rest) = crate::report::scan_highlights(&rows);
        rows.sort_by_key(|row| std::cmp::Reverse(row.size_bytes));
        let omitted: u128 = rows[5..].iter().map(|row| u128::from(row.size_bytes)).sum();
        prop_assert_eq!(shown.as_slice(), &rows[..5]);
        prop_assert_eq!(u128::from(rest), omitted.min(u128::from(u64::MAX)));
    }

    /// 036a760: the detail pane wrapped per code point, so a flag, a skin
    /// tone or an accent written as a combining mark was split between rows.
    /// The rows read back exactly, none is blank, and no grapheme is divided.
    #[test]
    fn wrapping_never_divides_a_grapheme(text in wrap_text(), max in 1usize..7) {
        let rows = crate::tui::wrap_columns(&text, max);
        prop_assert_eq!(rows.concat(), text.clone());
        prop_assert!(rows.len() == 1 || rows.iter().all(|row| !row.is_empty()), "{:?}", rows);
        let divided: usize = rows.iter().map(|row| graphemes(row).len()).sum();
        prop_assert_eq!(divided, graphemes(&text).len(), "a grapheme split: {:?}", rows);
    }

    /// acc53f9: a space past the pane edge hung at the end of its row, where
    /// the renderer clips it, so `Application Support` read as one name. Every
    /// row, spaces included, fits the width; only a single grapheme wider
    /// than the pane may overflow its own row.
    #[test]
    fn every_wrapped_row_fits_the_width(text in wrap_text(), max in 1usize..7) {
        for row in crate::tui::wrap_columns(&text, max) {
            prop_assert!(
                columns(&row) <= max || graphemes(&row).len() <= 1,
                "{:?} is wider than {}", row, max
            );
        }
    }

    /// b0aa29a: a space in a row's last cell reads as padding and joins the
    /// names on either side. A row that continues takes a space into its last
    /// cell only when that space is all the row holds (a one-column pane).
    #[test]
    fn a_continued_row_never_ends_in_a_space_at_the_edge(
        text in wrap_text(),
        max in 1usize..7,
    ) {
        let rows = crate::tui::wrap_columns(&text, max);
        for row in rows.iter().take(rows.len().saturating_sub(1)) {
            let at_edge = row.ends_with(' ') && columns(row) == max;
            prop_assert!(
                !at_edge || graphemes(row).len() == 1,
                "{:?} ends in a space at column {}: {:?}", row, max, rows
            );
        }
    }

    /// 0a1a9c2: after an apply that refused one folder and removed the next,
    /// the TUI said it had stopped. Several categories continue past a
    /// refusal, so an apply with errors that changed anything never claims it
    /// stopped, and one that changed nothing says so.
    #[test]
    fn a_failed_apply_never_claims_it_stopped(touched in 0usize..10_000) {
        let (_, status) = crate::tui::outcome_status(true, touched);
        prop_assert!(!status.to_ascii_lowercase().contains("stop"), "{}", status);
        prop_assert_eq!(touched == 0, status.contains("before any item"), "{}", status);
        let (_, status) = crate::tui::outcome_status(false, touched);
        prop_assert!(!status.to_ascii_lowercase().contains("stop"), "{}", status);
    }

    /// 43c0438: APFS folds the Kelvin sign onto `k` and the long s onto `s`,
    /// so a Solana keypair spelled with either still opens as
    /// `program-keypair.json` and must protect its tree. Any spelling the
    /// volume folds onto the suffix matches; changing any suffix letter to
    /// one it does not fold onto never does.
    #[test]
    fn keypair_names_match_as_the_volume_folds_them(
        prefix in "\\PC{0,12}",
        spelling in "-keypair.json"
            .chars()
            .map(|letter| {
                let mut options = vec![letter, letter.to_ascii_uppercase()];
                match letter {
                    'k' => options.push('\u{212a}'),
                    's' => options.push('\u{17f}'),
                    _ => {}
                }
                proptest::sample::select(options).boxed()
            })
            .collect::<Vec<_>>(),
        position in 0usize..13,
        replacement in proptest::sample::select(
            "abcdefghijklmnopqrstuvwxyz0123456789._-".chars().collect::<Vec<_>>(),
        ),
    ) {
        let suffix: String = spelling.iter().collect();
        let name = format!("{prefix}{suffix}");
        prop_assert!(
            crate::ops::artifacts::is_program_keypair_name(OsStr::new(&name)),
            "{:?} opens as a keypair but did not match", name
        );
        let original = "-keypair.json".chars().nth(position).unwrap_or('-');
        prop_assume!(replacement != original);
        let mut altered = spelling.clone();
        altered[position] = replacement;
        let altered = format!("{prefix}{}", altered.iter().collect::<String>());
        prop_assert!(
            !crate::ops::artifacts::is_program_keypair_name(OsStr::new(&altered)),
            "{:?} matched though no fold makes it a keypair", altered
        );
    }

    /// 0e4e8aa, d8d54ba: output without a `CPU_Speed_Limit` was nominal
    /// whatever it said, then nominal on any "has been recorded" note. Only
    /// the CPU power-status note makes the absence of a limit nominal; a limit
    /// is read as given; anything else is an error.
    #[test]
    fn thermal_is_nominal_only_on_the_cpu_note(
        thermal in any::<bool>(),
        performance in any::<bool>(),
        cpu in any::<bool>(),
        limit in proptest::option::of(0u8..=100),
        noise in proptest::collection::vec("[A-Za-z_ =0-9]{0,20}", 0..3),
        order in any::<u64>(),
    ) {
        let mut lines: Vec<String> = noise
            .into_iter()
            .filter(|line| !line.contains("CPU_Speed_Limit"))
            .collect();
        if thermal { lines.push(THERMAL_NOTE.into()); }
        if performance { lines.push(PERFORMANCE_NOTE.into()); }
        if cpu { lines.push(CPU_NOTE.into()); }
        if let Some(limit) = limit { lines.push(format!("CPU_Speed_Limit \t= {limit}")); }
        let count = lines.len();
        let turn = usize::try_from(order % (count as u64 + 1)).unwrap_or(0);
        lines.rotate_left(turn.min(count));
        let output = lines.iter().map(|line| format!("{line}\n")).collect::<String>();

        let parsed = crate::status::parse_thermal(&output);
        match (limit, cpu) {
            (Some(limit), _) => prop_assert_eq!(
                parsed.map(|thermal| thermal.cpu_speed_limit_percent).ok(),
                Some(Some(limit))
            ),
            (None, true) => prop_assert_eq!(
                parsed.map(|thermal| thermal.cpu_speed_limit_percent).ok(),
                Some(None)
            ),
            (None, false) => prop_assert!(
                parsed.is_err(),
                "no CPU reading was taken, yet {:?} read as nominal", output
            ),
        }
    }

    /// d03e320, 728ec4f: netstat skipped a link row it could not read and
    /// saturated its sums, then accepted a link row of any width. The totals
    /// are the exact sums of the link rows' counters, address rows never
    /// count, and a damaged link row or an overflowing sum refuses.
    #[test]
    fn netstat_totals_are_exact_or_refused(
        interfaces in proptest::collection::vec(interface(), 1..5),
        damage in row_damage(),
    ) {
        let output = netstat_output(&interfaces, damage);
        let parsed = crate::status::parse_netstat(&output);
        let received: u128 = interfaces.iter().map(|i| u128::from(i.ibytes)).sum();
        let sent: u128 = interfaces.iter().map(|i| u128::from(i.obytes)).sum();
        let fits = received <= u128::from(u64::MAX) && sent <= u128::from(u64::MAX);
        match (damage, fits) {
            (RowDamage::None, true) => {
                let network = parsed.map_err(|error| TestCaseError::fail(format!("{error:#}")))?;
                prop_assert_eq!(u128::from(network.received_bytes), received);
                prop_assert_eq!(u128::from(network.sent_bytes), sent);
            }
            _ => prop_assert!(parsed.is_err(), "accepted {:?} from {}", parsed.ok().map(|n| (n.received_bytes, n.sent_bytes)), output),
        }
    }

    /// cfd066c, eb8efdf: a Codex release spelled `0.156.1-` or `0.0156.0`
    /// read as a release. Exactly the installer's spellings parse to their
    /// core; a leading zero, an empty or extra number, or a dash with nothing
    /// after it is not a version.
    #[test]
    fn codex_versions_parse_only_canonical_spellings(
        (version, core) in codex_version(),
        damage in version_damage(),
    ) {
        prop_assert_eq!(crate::ops::agents::codex_version_core(&version), Some(core));
        let damaged = damage_version(&version, damage);
        prop_assert_eq!(
            crate::ops::agents::codex_version_core(&damaged),
            None,
            "{:?} (from {:?}) read as a release", damaged, version
        );
    }

    /// 728ec4f, 9cfb9f7, 9d07549: `lsof`'s text was misread where it escaped a
    /// name or left one out. What a process holds lies in a folder exactly when
    /// its name continues the folder's by whole components, whatever the names
    /// are made of, and one without a name refuses its own volume only.
    #[test]
    fn a_held_file_lies_in_a_folder_by_its_name_or_refuses(
        folder in proptest::sample::select(HELD_NAMES),
        places in proptest::collection::vec(place(), 0..6),
    ) {
        use std::os::unix::fs::MetadataExt;

        let fixture = crate::ops::TestFixture::new("held-places");
        let folder = fixture.path().join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let device = std::fs::metadata(&folder).unwrap().dev();
        let name = folder.canonicalize().unwrap();
        let held: Vec<Held> = places
            .iter()
            .map(|place| match place {
                Place::Inside(names) => Held::Named(name.join(names.join("/"))),
                Place::Beside(more) => {
                    let mut beside = name.clone().into_os_string();
                    beside.push(more);
                    Held::Named(beside.into())
                }
                Place::Above => Held::Named(name.parent().unwrap().to_path_buf()),
                Place::Unnamed { same_volume: true } => Held::Unnamed { device },
                Place::Unnamed { same_volume: false } => Held::Unnamed { device: device + 1 },
            })
            .collect();
        let refused = places
            .iter()
            .any(|place| matches!(place, Place::Unnamed { same_volume: true }));
        let expected: Vec<PathBuf> = places
            .iter()
            .filter_map(|place| match place {
                Place::Inside(names) => Some(names.join("/").into()),
                _ => None,
            })
            .collect();

        let found = crate::liveness::inside(&held, &folder);
        prop_assert_eq!(found.is_err(), refused, "{:?}", found);
        if let Ok(found) = found {
            prop_assert_eq!(found, expected.iter().map(PathBuf::as_path).collect::<Vec<_>>());
        }
    }

    /// 0c761f8: the apply JSON joined journal results by the target's lossy
    /// text, so two names differing only in bytes that are not UTF-8 shared a
    /// result. Each item reads exactly what was journaled for its own path.
    #[test]
    fn apply_results_join_each_item_by_its_exact_path(
        names in proptest::collection::btree_set(
            proptest::collection::vec(
                prop_oneof![Just(b'a'), Just(0xfe_u8), Just(0xff_u8)],
                1..4,
            ),
            1..6,
        ),
        outcomes in proptest::collection::vec(0u8..3, 6),
    ) {
        let paths: Vec<PathBuf> = names
            .iter()
            .map(|name| {
                let mut bytes = b"/nonexistent-devtrim-properties/".to_vec();
                bytes.extend_from_slice(name);
                PathBuf::from(OsStr::from_bytes(&bytes))
            })
            .collect();
        let findings: Vec<Finding> = paths
            .iter()
            .map(|path| Finding::new("item", Some(path.clone()), 1, "note", 1, Action::Trash))
            .collect();
        let mut records = Vec::new();
        for (path, outcome) in paths.iter().zip(&outcomes) {
            let attempt =
                crate::journal::JournalRecord::filesystem_attempt("caches", "trash", path, 1);
            match outcome {
                1 => records.push(crate::journal::JournalRecord::result(
                    &attempt,
                    &Ok::<(), anyhow::Error>(()),
                )),
                2 => records.push(crate::journal::JournalRecord::result(
                    &attempt,
                    &Err::<(), _>(anyhow::anyhow!("refused")),
                )),
                _ => {}
            }
        }

        let results = crate::report::item_results(&findings, &records);

        let expected: Vec<(usize, &str)> = outcomes
            .iter()
            .take(paths.len())
            .enumerate()
            .map(|(index, outcome)| {
                (index, ["not_attempted", "ok", "error"][usize::from(*outcome)])
            })
            .collect();
        let read: Vec<(usize, &str)> =
            results.iter().map(|item| (item.finding, item.status)).collect();
        prop_assert_eq!(read, expected);
    }

    /// 0c761f8: compare the join to a linear scan over independent target IDs.
    #[test]
    fn apply_results_keep_plan_order_and_first_error(
        plan in proptest::collection::vec(0usize..5, 0..16),
        events in proptest::collection::vec((0usize..4, any::<bool>()), 0..24),
    ) {
        use crate::journal::JournalRecord;
        use crate::report::CommandAuthority;
        let mut targets = Vec::new();
        let mut attempts = Vec::new();
        for suffix in [0xfe, 0xff] {
            let path = Path::new("/nonexistent-devtrim-properties").join(OsStr::from_bytes(&[suffix]));
            attempts.push(JournalRecord::filesystem_attempt("caches", "trash", &path, 1));
            targets.push(Finding::new("cache", Some(path), 1, "note", 1, Action::Trash));
        }
        for host in ["unix:///a.sock", "unix:///b.sock"] {
            let command = CommandAuthority::DockerImagePrune { host: host.into() };
            let (program, args) = command.parts();
            attempts.push(JournalRecord::command_attempt("docker", program, &args, 1));
            targets.push(Finding::command("images", 1, "note", 5, command));
        }
        targets.push(Finding::new("report", None, 0, "note", 0, Action::Info));
        let findings: Vec<_> = plan.iter().map(|&id| targets[id].clone()).collect();
        let records: Vec<_> = events.iter().enumerate().map(|(index, &(id, failed))| {
            let outcome = if failed { Err(anyhow::anyhow!("failure {index}")) } else { Ok(()) };
            JournalRecord::result(&attempts[id], &outcome)
        }).collect();
        let mut actual = crate::report::item_results(&findings, &records).into_iter();
        for (index, id) in plan.into_iter().enumerate() {
            if id == attempts.len() {
                continue;
            }
            let result = actual.next().ok_or_else(|| TestCaseError::fail("missing item"))?;
            let error = events.iter().position(|&event| event == (id, true))
                .map(|position| format!("failure {position}"));
            let status = if error.is_some() {
                "error"
            } else if events.contains(&(id, false)) {
                "ok"
            } else {
                "not_attempted"
            };
            prop_assert_eq!((result.finding, result.status, result.error), (index, status, error));
            prop_assert_eq!(result.path, findings[index].path.clone());
        }
        prop_assert!(actual.next().is_none());
    }

    /// 15bf6af: a Docker size with no unit, an unknown unit or a negative
    /// number read as some number of bytes (`5XB` as 5, `-1GB` as 0). A known
    /// unit gives the exact byte count; anything else refuses.
    #[test]
    fn docker_sizes_are_exact_or_refused(
        count in 0u64..100_000,
        unit in proptest::sample::select(DOCKER_UNITS),
        percent in proptest::option::of(0u8..=100),
        unknown in "[A-Za-z]{0,4}",
    ) {
        let (spelling, multiplier) = unit;
        let share = percent.map(|p| format!(" ({p}%)")).unwrap_or_default();
        let size = crate::ops::docker::parse_size(&format!("{count}{spelling}{share}"))
            .map_err(|error| TestCaseError::fail(format!("{error:#}")))?;
        prop_assert_eq!(size, count * multiplier);
        prop_assert!(
            crate::ops::docker::parse_size(&format!("-{}{spelling}", count.max(1))).is_err(),
            "a negative size read as a byte count"
        );
        prop_assume!(!KNOWN_DOCKER_UNITS.contains(&unknown.to_ascii_lowercase().as_str()));
        prop_assert!(
            crate::ops::docker::parse_size(&format!("{count}{unknown}")).is_err(),
            "{}{} read as a byte count", count, unknown
        );
    }

    /// f1ae56b: the working-simulator disclosure saturated its byte total,
    /// so simctl sizes past `u64::MAX` reported a capped number as fact. The
    /// disclosure carries the exact sum, or is left out when the sum does
    /// not fit or is zero.
    #[test]
    fn simulator_disclosure_is_the_exact_total_or_absent(
        sizes in proptest::collection::vec(byte_count(), 1..5),
    ) {
        let home = PathBuf::from("/nonexistent-devtrim-properties/home");
        let root = home.join("Library/Developer/CoreSimulator/Devices");
        let devices = sizes
            .iter()
            .enumerate()
            .map(|(index, size)| {
                format!(
                    r#"{{"udid":"DEV-{index}","isAvailable":true,"name":"iPhone","dataPathSize":{size},"dataPath":"{}/DEV-{index}/data"}}"#,
                    root.display()
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let output = format!(r#"{{"devices":{{"runtime":[{devices}]}}}}"#);
        let ctx = crate::safety::Ctx::for_test(home);

        let disclosure =
            crate::ops::simulators::available_device_disclosure(&output, root, &ctx);

        let total: u128 = sizes.iter().map(|size| u128::from(*size)).sum();
        match disclosure {
            Some(finding) => {
                prop_assert!(total > 0 && total <= u128::from(u64::MAX));
                prop_assert_eq!(u128::from(finding.size_bytes), total);
                prop_assert_eq!(finding.action, Action::None);
            }
            None => prop_assert!(
                total == 0 || total > u128::from(u64::MAX),
                "a total of {} that fits was left out", total
            ),
        }
    }

    /// Invariant F7 (`docs/invariants.md`): `effective_actions` preserves
    /// finding count and targets, leaves findings untouched when `shred` is
    /// false, only maps `Trash` -> `Shred` (raising danger to at least 9) when
    /// `shred` is true, never changes `Info`/`None`/`Command`, and never
    /// lowers any finding's danger.
    #[test]
    fn effective_actions_never_widens_or_adds_targets(
        specs in proptest::collection::vec(finding_spec(), 0..20),
        shred in any::<bool>(),
    ) {
        let mut findings: Vec<Finding> = specs
            .iter()
            .map(|(has_path, label, size_bytes, danger, choice)| {
                let path = has_path.then(|| {
                    PathBuf::from(format!("/nonexistent-devtrim-properties/{label}"))
                });
                let action = match choice {
                    ActionChoice::Trash => Action::Trash,
                    ActionChoice::Shred => Action::Shred,
                    ActionChoice::Command(program, arguments) => Action::Command {
                        program: program.clone(),
                        args: arguments.clone(),
                    },
                    ActionChoice::Info => Action::Info,
                    ActionChoice::None => Action::None,
                };
                Finding::new(label.clone(), path, *size_bytes, "note", *danger, action)
            })
            .collect();
        let before = findings.clone();

        crate::report::effective_actions(&mut findings, shred);

        prop_assert_eq!(findings.len(), before.len());
        for (updated, original) in findings.iter().zip(before.iter()) {
            prop_assert_eq!(&updated.label, &original.label);
            prop_assert_eq!(&updated.path, &original.path);
            prop_assert_eq!(updated.target(), original.target());
            prop_assert_eq!(updated.size_bytes, original.size_bytes);
            prop_assert_eq!(&updated.note, &original.note);
            prop_assert!(updated.danger >= original.danger);
            if !shred {
                prop_assert_eq!(&updated.action, &original.action);
                prop_assert_eq!(updated.danger, original.danger);
            } else {
                match &original.action {
                    Action::Trash => {
                        prop_assert_eq!(&updated.action, &Action::Shred);
                        prop_assert_eq!(updated.danger, original.danger.max(9));
                    }
                    other => {
                        prop_assert_eq!(&updated.action, other);
                        prop_assert_eq!(updated.danger, original.danger);
                    }
                }
            }
        }
    }

    /// ce9f107 (D-17): APFS full-casefolding maps `U+017F` (long s) onto `s`,
    /// so `is_source_packages` matches any ASCII-case or long-s spelling of
    /// `SourcePackages` and rejects prefixed, suffixed, or single-char edits.
    #[test]
    fn source_packages_matches_apfs_full_casefold(
        spelling in "sourcepackages"
            .chars()
            .map(|letter| {
                let mut options = vec![letter, letter.to_ascii_uppercase()];
                if letter == 's' {
                    options.push('\u{017f}');
                }
                proptest::sample::select(options).boxed()
            })
            .collect::<Vec<_>>(),
        prefix in "[A-Za-z0-9._-]{1,6}",
        suffix in "[A-Za-z0-9._-]{1,6}",
        position in 0usize..14,
        replacement in proptest::sample::select(
            "abcdefghijklmnopqrstuvwxyz0123456789._-".chars().collect::<Vec<_>>(),
        ),
    ) {
        let exact: String = spelling.iter().collect();
        prop_assert!(
            crate::ops::xcode::is_source_packages(OsStr::new(&exact)),
            "{:?} is an APFS SourcePackages spelling but did not match", exact
        );
        prop_assert!(
            !crate::ops::xcode::is_source_packages(OsStr::new(&format!("{prefix}{exact}"))),
            "prefixed {:?} matched as SourcePackages", format!("{prefix}{exact}")
        );
        prop_assert!(
            !crate::ops::xcode::is_source_packages(OsStr::new(&format!("{exact}{suffix}"))),
            "suffixed {:?} matched as SourcePackages", format!("{exact}{suffix}")
        );
        let original = "sourcepackages".chars().nth(position).unwrap_or('s');
        prop_assume!(replacement != original);
        let mut altered = spelling.clone();
        altered[position] = replacement;
        let altered: String = altered.iter().collect();
        prop_assert!(
            !crate::ops::xcode::is_source_packages(OsStr::new(&altered)),
            "{:?} matched though no APFS fold makes it SourcePackages", altered
        );
    }

    /// ce9f107 (D-17, D-18): `reject_non_normal_raw_path` accepts pure normal
    /// paths (absolute or relative, including dot-containing names like `.git`)
    /// and refuses any path containing `.`, `..`, or empty interior/trailing
    /// segments.
    #[test]
    fn non_normal_raw_paths_are_always_refused(
        segments in proptest::collection::vec(proptest::sample::select(NORMAL_SEGMENTS), 1..6),
        absolute in any::<bool>(),
        damage in raw_path_damage(),
    ) {
        let joined = segments.join("/");
        let normal = if absolute {
            format!("/{joined}")
        } else {
            joined
        };
        prop_assert!(
            crate::ops::reject_non_normal_raw_path(Path::new(&normal), "target").is_ok(),
            "normal path {:?} was refused", normal
        );

        let damaged = match damage {
            RawPathDamage::InsertCurDir(at) => {
                let mut parts: Vec<&str> = segments.clone();
                parts.insert(at % (parts.len() + 1), ".");
                if absolute {
                    format!("/{}", parts.join("/"))
                } else {
                    parts.join("/")
                }
            }
            RawPathDamage::InsertParentDir(at) => {
                let mut parts: Vec<&str> = segments.clone();
                parts.insert(at % (parts.len() + 1), "..");
                if absolute {
                    format!("/{}", parts.join("/"))
                } else {
                    parts.join("/")
                }
            }
            RawPathDamage::DoubleSlash(at) => {
                let mut parts: Vec<&str> = segments.clone();
                let index = if absolute {
                    at % (parts.len() + 1)
                } else {
                    1 + (at % parts.len())
                };
                parts.insert(index, "");
                if absolute {
                    format!("/{}", parts.join("/"))
                } else {
                    parts.join("/")
                }
            }
            RawPathDamage::TrailingSlash => format!("{normal}/"),
            RawPathDamage::EmptyPath => String::new(),
            RawPathDamage::BareRoot => "/".into(),
        };
        prop_assert!(
            crate::ops::reject_non_normal_raw_path(Path::new(&damaged), "target").is_err(),
            "non-normal path {:?} was accepted", damaged
        );
    }

    /// 9cfb9f7 (D-13): `confine_git_path` strips every relative or empty
    /// `PATH` entry, removes `PATH` entirely when none are absolute, and
    /// preserves all absolute entries in order.
    #[test]
    fn confine_git_path_keeps_only_absolute_entries(
        entries in proptest::collection::vec(path_entry(), 0..10),
    ) {
        let joined = entries
            .iter()
            .map(|entry| match entry {
                PathEntry::Absolute(path) | PathEntry::Relative(path) => *path,
            })
            .collect::<Vec<_>>()
            .join(":");
        let expected_absolute: Vec<PathBuf> = entries
            .iter()
            .filter_map(|entry| match entry {
                PathEntry::Absolute(path) => Some(PathBuf::from(path)),
                PathEntry::Relative(_) => None,
            })
            .collect();

        let mut command = Command::new("git");
        crate::ops::project::confine_git_path(&mut command, Some(OsStr::new(&joined)))
            .map_err(|error| TestCaseError::fail(format!("{error:#}")))?;
        let path_setting = command
            .get_envs()
            .find(|(key, _)| *key == "PATH")
            .map(|(_, value)| value.map(OsStr::to_owned));

        if expected_absolute.is_empty() {
            prop_assert_eq!(path_setting, Some(None));
        } else {
            let Some(Some(confined)) = path_setting else {
                return Err(TestCaseError::fail("expected confined PATH to be set"));
            };
            let actual: Vec<PathBuf> = std::env::split_paths(&confined).collect();
            prop_assert!(actual.iter().all(|entry| entry.is_absolute()));
            prop_assert_eq!(actual, expected_absolute);
        }

        let mut unset = Command::new("git");
        crate::ops::project::confine_git_path(&mut unset, None)
            .map_err(|error| TestCaseError::fail(format!("{error:#}")))?;
        prop_assert_eq!(unset.get_envs().count(), 0);
    }

    /// 09b10a9, 728ec4f: terminal sanitization escapes all C0, DEL, C1, ANSI
    /// CSI/OSC starters, and Unicode bidi overrides/isolates while preserving
    /// safe ASCII and UTF-8 text verbatim.
    #[test]
    fn terminal_sanitization_strips_all_controls_and_bidi(
        mixed in proptest::collection::vec(
            prop_oneof![
                proptest::sample::select(TERMINAL_SAFE_PIECES),
                proptest::sample::select(TERMINAL_HOSTILE_PIECES),
            ],
            0..24,
        ),
        safe_only in proptest::collection::vec(proptest::sample::select(TERMINAL_SAFE_PIECES), 0..16),
    ) {
        let hostile_input = mixed.concat();
        let sanitized = crate::report::terminal_safe(&hostile_input);
        prop_assert!(
            !sanitized.chars().any(|character| is_forbidden_terminal_char(character, false)),
            "raw control/bidi remained in terminal_safe({:?}) -> {:?}", hostile_input, sanitized
        );

        let sanitized_multiline = crate::report::terminal_safe_text(&hostile_input);
        prop_assert!(
            !sanitized_multiline
                .chars()
                .any(|character| is_forbidden_terminal_char(character, true)),
            "raw control/bidi remained in terminal_safe_text({:?}) -> {:?}",
            hostile_input,
            sanitized_multiline
        );

        let safe_input = safe_only.concat();
        prop_assert_eq!(crate::report::terminal_safe(&safe_input), safe_input);
    }

    /// 5f8e505, 0.16.0: Docker builder names follow `[A-Za-z0-9][A-Za-z0-9_.-]{0,127}`
    /// and local Docker hosts must be normalized absolute `unix://` socket paths
    /// with a filename, refusing `tcp://`, `ssh://`, `http://`, relative paths,
    /// and `..`.
    #[test]
    fn docker_builder_name_and_local_host_grammar(
        first in proptest::sample::select(
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"
                .chars()
                .collect::<Vec<_>>(),
        ),
        rest in proptest::collection::vec(
            proptest::sample::select(
                "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_.-"
                    .chars()
                    .collect::<Vec<_>>(),
            ),
            0..127,
        ),
        builder_damage in builder_name_damage(),
        socket_segments in proptest::collection::vec("[a-z0-9._-]{1,10}", 1..5),
    ) {
        let mut valid_name = String::with_capacity(1 + rest.len());
        valid_name.push(first);
        valid_name.extend(rest);
        prop_assert!(
            crate::ops::docker::is_valid_builder_name(&valid_name),
            "valid builder name {:?} was rejected", valid_name
        );

        let invalid_name = match builder_damage {
            BuilderNameDamage::Empty => String::new(),
            BuilderNameDamage::TooLong => "a".repeat(129),
            BuilderNameDamage::BadFirst(bad) => format!("{bad}{valid_name}").chars().take(128).collect(),
            BuilderNameDamage::BadRest(bad) => format!("{first}{bad}"),
        };
        prop_assert!(
            !crate::ops::docker::is_valid_builder_name(&invalid_name),
            "invalid builder name {:?} was accepted", invalid_name
        );

        let socket_segments: Vec<String> = socket_segments
            .into_iter()
            .map(|segment| {
                if segment == "." || segment == ".." {
                    "sock".to_string()
                } else {
                    segment
                }
            })
            .collect();
        let valid_host = format!("unix:///{}", socket_segments.join("/"));
        prop_assert!(
            crate::ops::docker::is_local_docker_host(&valid_host),
            "valid local docker host {:?} was rejected", valid_host
        );

        for rejected in [
            format!("tcp://{}", socket_segments.join("/")),
            format!("ssh://{}", socket_segments.join("/")),
            format!("http://{}", socket_segments.join("/")),
            format!("unix://{}", socket_segments.join("/")),
            format!("unix://./{}", socket_segments.join("/")),
            format!("unix:///../{}", socket_segments.join("/")),
            format!("unix:///{}/..", socket_segments.join("/")),
            "unix:///".to_string(),
            "unix://".to_string(),
        ] {
            prop_assert!(
                !crate::ops::docker::is_local_docker_host(&rejected),
                "non-local or non-normal docker host {:?} was accepted", rejected
            );
        }
    }

    /// `src/volume.rs`: valid byte sizes with binary and decimal units parse
    /// accurately without overflow or panic, while negative, blank, malformed,
    /// unknown-unit, overlong, and overflowing inputs are refused.
    #[test]
    fn volume_size_parsing_roundtrips_and_rejects_malformed(
        whole in 0u64..100_000,
        fraction_digits in "[0-9]{0,6}",
        unit in proptest::sample::select(VOLUME_UNITS),
        unknown_unit in "[A-Za-z]{1,4}",
        arbitrary in "\\PC{0,48}",
    ) {
        let _ = crate::volume::parse_size(&arbitrary);

        let (spelling, multiplier) = unit;
        let text = if fraction_digits.is_empty() {
            format!("{whole}{spelling}")
        } else {
            format!("{whole}.{fraction_digits}{spelling}")
        };
        let scale = 1_000_000_000_000_000_000u128;
        let padding = u32::try_from(18 - fraction_digits.len()).unwrap_or(0);
        let fraction_value: u128 = if fraction_digits.is_empty() {
            0
        } else {
            fraction_digits.parse::<u128>().unwrap_or(0) * 10u128.pow(padding)
        };
        let expected = u128::from(whole)
            .checked_mul(scale)
            .and_then(|scaled| scaled.checked_add(fraction_value))
            .and_then(|scaled| scaled.checked_mul(multiplier))
            .map(|scaled| scaled / scale)
            .and_then(|bytes| u64::try_from(bytes).ok());

        if text.chars().count() <= 32 {
            match expected {
                Some(expected_bytes) => {
                    let parsed = crate::volume::parse_size(&text)
                        .map_err(|error| TestCaseError::fail(format!("{text}: {error}")))?;
                    prop_assert_eq!(parsed.bytes, expected_bytes);
                    prop_assert_eq!(parsed.spelled, text);
                }
                None => prop_assert!(
                    crate::volume::parse_size(&text).is_err(),
                    "overflowing size {:?} was accepted", text
                ),
            }
        }

        let negative = format!("-{whole}{spelling}");
        prop_assert!(crate::volume::parse_size(&negative).is_err());
        prop_assert!(crate::volume::parse_size("").is_err());
        prop_assert!(crate::volume::parse_size("16777216TiB").is_err());
        prop_assert!(crate::volume::parse_size("18446744073709551616").is_err());
        prop_assert!(crate::volume::parse_size(".5G").is_err());
        prop_assert!(crate::volume::parse_size("5.G").is_err());
        prop_assert!(crate::volume::parse_size("+5").is_err());

        prop_assume!(!KNOWN_VOLUME_UNITS.contains(&unknown_unit.to_ascii_lowercase().as_str()));
        prop_assert!(
            crate::volume::parse_size(&format!("{whole}{unknown_unit}")).is_err(),
            "unknown unit {}{} was accepted", whole, unknown_unit
        );
    }

    #[test]
    fn normalized_roots_match_all_ancestor_checks(
        paths in proptest::collection::vec(
            proptest::string::string_regex("/?(a|a-b|a/b|aa|\\.|\\.\\.|/){0,6}").unwrap(),
            0..45,
        ),
    ) {
        let paths: Vec<_> = paths.into_iter().map(PathBuf::from).collect();
        let mut expected: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
        expected.sort_unstable();
        expected.dedup();
        expected.retain(|path| !paths.iter().any(|other| other != path && path.starts_with(other)));
        prop_assert_eq!(crate::ops::project::normalized_roots(&paths), expected);
    }

    /// `src/safety.rs` (`clean`, `is_config_protected`): `clean` eliminates all
    /// `.` and `..` components, keeps rooted paths rooted, and `protect`
    /// matching is invariant across ASCII case and Unicode NFC vs NFD forms.
    #[test]
    fn clean_path_eliminates_parent_and_current_components(
        raw_segments in proptest::collection::vec(
            proptest::sample::select(&["a", "b", "c", ".", "..", "café", "cafe\u{301}"]),
            1..8,
        ),
        absolute in any::<bool>(),
        protect_segments in proptest::collection::vec(
            proptest::sample::select(PROTECT_WORDS),
            1..4,
        ),
        case_mask in any::<u64>(),
        use_nfd_in_protect in any::<bool>(),
        descendant in proptest::option::of("[a-z]{1,6}"),
    ) {
        let raw_joined = raw_segments.join("/");
        let raw_path = PathBuf::from(if absolute {
            format!("/{raw_joined}")
        } else {
            raw_joined
        });
        let cleaned = crate::safety::clean(&raw_path);
        prop_assert!(
            cleaned
                .components()
                .all(|component| !matches!(component, Component::CurDir | Component::ParentDir)),
            "clean({:?}) kept dot component: {:?}", raw_path, cleaned
        );
        if raw_path.is_absolute() {
            prop_assert!(cleaned.is_absolute());
        }
        prop_assert_eq!(crate::safety::clean(&cleaned), cleaned.clone());

        let base = "/nonexistent-devtrim-properties";
        let protect_entry = PathBuf::from(format!(
            "{base}/{}",
            protect_segments
                .iter()
                .map(|word| if use_nfd_in_protect {
                    word.nfd().collect::<String>()
                } else {
                    word.nfc().collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("/")
        ));
        let query_segments: Vec<String> = protect_segments
            .iter()
            .enumerate()
            .map(|(index, word)| {
                let cased = toggle_protect_case(word, case_mask.rotate_left(index as u32));
                if use_nfd_in_protect {
                    cased.nfc().collect::<String>()
                } else {
                    cased.nfd().collect::<String>()
                }
            })
            .collect();
        let mut query = PathBuf::from(format!("{base}/{}", query_segments.join("/")));
        if let Some(child) = descendant {
            query.push(child);
        }
        prop_assert!(
            crate::safety::is_config_protected(&query, std::slice::from_ref(&protect_entry)),
            "{:?} failed to match protect entry {:?}", query, protect_entry
        );

        let mut sibling = PathBuf::from(base);
        for segment in query_segments.iter().take(query_segments.len() - 1) {
            sibling.push(segment);
        }
        sibling.push("unrelated-other-folder");
        prop_assert!(
            !crate::safety::is_config_protected(&sibling, std::slice::from_ref(&protect_entry)),
            "unrelated sibling {:?} matched protect entry {:?}", sibling, protect_entry
        );
    }

    /// ecbd9c7: match entire components across letter cases, at any depth.
    #[test]
    fn repository_and_dependency_names_ignore_case_but_not_suffixes(
        mask in any::<u64>(),
        depth in 0usize..8,
    ) {
        let git = toggle_protect_case(".git", mask);
        let modules = toggle_protect_case("node_modules", mask);
        prop_assert!(crate::safety::is_git_metadata_name(OsStr::new(&git)));
        let other_git = format!("{git}ignore");
        prop_assert!(!crate::safety::is_git_metadata_name(OsStr::new(&other_git)));
        let path = Path::new("/repo").join(&modules);
        prop_assert!(!crate::ops::has_node_modules_ancestor(&path));
        let child = format!("{}target", "sub/".repeat(depth));
        prop_assert!(crate::ops::has_node_modules_ancestor(&path.join(&child)));
        let other = Path::new("/repo").join(format!("{modules}.old")).join(child);
        prop_assert!(!crate::ops::has_node_modules_ancestor(&other));
    }

    /// 99eb991 (D-16): `ends_with_non_normal_component` refuses `.`, `..`,
    /// trailing `/`, `/.`, and `/..` on `gitdir:` pointers while accepting any
    /// normal leaf component.
    #[test]
    fn worktree_gitdir_rejects_non_normal_endings(
        segments in proptest::collection::vec(proptest::sample::select(NORMAL_SEGMENTS), 1..5),
        absolute in any::<bool>(),
        ending in proptest::sample::select(&["/", "/.", "/.."]),
    ) {
        let joined = segments.join("/");
        let normal = if absolute {
            format!("/{joined}")
        } else {
            joined
        };
        prop_assert!(
            !crate::worktrees::ends_with_non_normal_component(Path::new(&normal)),
            "normal gitdir {:?} was rejected", normal
        );
        let non_normal = format!("{normal}{ending}");
        prop_assert!(
            crate::worktrees::ends_with_non_normal_component(Path::new(&non_normal)),
            "non-normal gitdir {:?} was accepted", non_normal
        );
        prop_assert!(crate::worktrees::ends_with_non_normal_component(Path::new(".")));
        prop_assert!(crate::worktrees::ends_with_non_normal_component(Path::new("..")));
    }

    /// 0.21: `plan_digest` must change whenever any actionable finding's size,
    /// danger, path, or action mutates, and must be deterministic across calls.
    #[test]
    fn plan_digest_detects_any_target_size_danger_or_action_mutation(
        size_a in 1u64..10_000_000_000,
        size_b in 1u64..10_000_000_000,
        danger in 1u8..=8,
        shred in any::<bool>(),
    ) {
        let base = Finding::new(
            "cache",
            Some(PathBuf::from("/tmp/devtrim-prop/cache")),
            size_a,
            "note",
            danger,
            Action::Trash,
        );
        let d1 = crate::report::plan_digest("caches", std::slice::from_ref(&base));
        let d2 = crate::report::plan_digest("caches", std::slice::from_ref(&base));
        prop_assert_eq!(&d1, &d2);
        prop_assert_eq!(d1.len(), 64);

        let diff_op = crate::report::plan_digest("agents", std::slice::from_ref(&base));
        prop_assert_ne!(&d1, &diff_op);

        if size_a != size_b {
            let resized = Finding::new(
                "cache",
                Some(PathBuf::from("/tmp/devtrim-prop/cache")),
                size_b,
                "note",
                danger,
                Action::Trash,
            );
            prop_assert_ne!(&d1, &crate::report::plan_digest("caches", &[resized]));
        }
        if shred {
            let shredded = Finding::new(
                "cache",
                Some(PathBuf::from("/tmp/devtrim-prop/cache")),
                size_a,
                "note",
                danger,
                Action::Shred,
            );
            prop_assert_ne!(&d1, &crate::report::plan_digest("caches", &[shredded]));
        }
        let owned_by = |project: &str| {
            let owned = base.clone().with_project(Path::new(project));
            crate::report::plan_digest("caches", &[owned])
        };
        prop_assert_ne!(owned_by("/tmp/devtrim-prop"), owned_by("/tmp/devtrim-prop/nested"), "PV preview/project-binding");
        // Path, danger, and Buildx CommandAuthority node mutations must all alter the digest.
        let moved = Finding::new(
            "cache",
            Some(PathBuf::from("/tmp/devtrim-prop/cache-other")),
            size_a,
            "note",
            danger,
            Action::Trash,
        );
        prop_assert_ne!(&d1, &crate::report::plan_digest("caches", &[moved]));

        let riskier = Finding::new(
            "cache",
            Some(PathBuf::from("/tmp/devtrim-prop/cache")),
            size_a,
            "note",
            danger.saturating_add(1),
            Action::Trash,
        );
        prop_assert_ne!(&d1, &crate::report::plan_digest("caches", &[riskier]));

        let buildx_a = Finding::command(
            "buildx",
            size_a,
            "note",
            danger,
            crate::report::CommandAuthority::DockerBuildxPrune {
                host: "unix:///var/run/docker.sock".into(),
                builder: "b1".into(),
                nodes: vec![crate::report::BuildxNodeIdentity {
                    name: "n0".into(),
                    endpoint: "unix:///var/run/docker.sock".into(),
                    ids: vec!["cid-a".into()],
                }],
            },
        );
        let buildx_b = Finding::command(
            "buildx",
            size_a,
            "note",
            danger,
            crate::report::CommandAuthority::DockerBuildxPrune {
                host: "unix:///var/run/docker.sock".into(),
                builder: "b1".into(),
                nodes: vec![crate::report::BuildxNodeIdentity {
                    name: "n0".into(),
                    endpoint: "unix:///var/run/docker.sock".into(),
                    ids: vec!["cid-b".into()],
                }],
            },
        );
        prop_assert_ne!(
            crate::report::plan_digest("docker", &[buildx_a]),
            crate::report::plan_digest("docker", &[buildx_b])
        );
    }

    /// 0.21: the first sufficient prefix of the full ranking is the whole plan.
    #[test]
    fn free_least_regret_is_monotone_in_rebuild_cost_and_bounded(
        target in prop_oneof![Just(0u64), Just(u64::MAX), 0u64..50_000],
        entries in proptest::collection::vec((prop_oneof![8 => 1u64..10_000, 1 => Just(u64::MAX)], 1u8..=10, 0u8..4), 0..20),
    ) {
        use crate::report::RebuildCost;
        let items: Vec<(&'static str, Finding)> = entries
            .into_iter()
            .enumerate()
            .map(|(index, (bytes, danger, cost_idx))| {
                let cost = match cost_idx {
                    0 => RebuildCost::None,
                    1 => RebuildCost::Redownload,
                    2 => RebuildCost::Rebuild,
                    _ => RebuildCost::Irreplaceable,
                };
                let finding = Finding::new(
                    format!("item-{index}"),
                    Some(PathBuf::from(format!("/tmp/prop/{index}"))),
                    bytes,
                    "note",
                    danger,
                    Action::Trash,
                )
                .with_rebuild(cost, "hint");
                ("caches", finding)
            })
            .collect();
        let mut ranked = items.clone();
        ranked.sort_by_key(|(_, item)| (
            item.effective_rebuild_cost(), item.danger, std::cmp::Reverse(item.size_bytes), item.label.clone()
        ));
        let plan = crate::free::select_least_regret(target, items, Vec::new());
        let mut total = 0u128;
        let mut count = 0;
        for (_, item) in &ranked {
            if total < u128::from(target) {
                count += 1;
            }
            total += u128::from(item.size_bytes);
        }
        prop_assert_eq!(&plan.items[..], &ranked[..count]);
        let selected: u128 = plan.items.iter().map(|(_, item)| u128::from(item.size_bytes)).sum();
        prop_assert_eq!(plan.selected_bytes, u64::try_from(selected).unwrap_or(u64::MAX));
        prop_assert_eq!(plan.total_available_bytes, u64::try_from(total).unwrap_or(u64::MAX));
        prop_assert_eq!(plan.shortfall_bytes(), target.saturating_sub(plan.selected_bytes));
    }

    /// 0.21: `growth::compute` never predicts a finite runway when free space
    /// stayed constant or grew, and never returns NaN or Inf.
    #[test]
    fn growth_runway_is_none_unless_free_space_shrank(
        base_free in 0u64..1_000_000_000_000,
        now_free in prop_oneof![Just(0u64), 0u64..1_000_000_000_000],
        elapsed_secs in prop_oneof![Just(0u64), Just(3599u64), Just(3600u64), 0u64..(30 * 86_400)],
        old_size in 0u64..5_000_000_000,
        offset in -1i64..=1,
    ) {
        use std::collections::BTreeMap;
        let base_ts = 1_700_000_000u64;
        let threshold = (500 * 1024 * 1024).max(old_size.div_ceil(4));
        let new_size = old_size + threshold.saturating_add_signed(offset);
        let base = crate::growth::Snapshot {
            ts: base_ts,
            free_bytes: base_free,
            total_bytes: 2_000_000_000_000,
            categories: BTreeMap::from([("caches".into(), old_size)]),
        };
        let current = crate::growth::Snapshot {
            ts: base_ts.saturating_add(elapsed_secs),
            free_bytes: now_free,
            total_bytes: 2_000_000_000_000,
            categories: BTreeMap::from([("caches".into(), new_size)]),
        };
        let report = crate::growth::compute(&[base], current, 7, false, Vec::new());
        let should_predict = elapsed_secs >= 3600 && now_free > 0
            && base_free.saturating_sub(now_free) * 86_400 > elapsed_secs;
        prop_assert_eq!(report.days_until_full.is_some(), should_predict);
        prop_assert_eq!(report.categories.len(), 1);
        prop_assert_eq!(report.categories[0].anomaly, elapsed_secs > 0 && offset >= 0);
        if let Some(days) = report.days_until_full {
            prop_assert!(days.is_finite() && days >= 0.0);
            prop_assert!(now_free < base_free);
        }
    }

    /// D-22 / 0.22: `engine::byte_exact_bytes` and `engine::byte_exact_argv`
    /// produce strictly printable ASCII (`0x20..=0x7E`, zero RTL/controls/homoglyphs)
    /// and are injective across arbitrary byte slices and argument lists.
    #[test]
    fn byte_exact_confirm_renderers_are_injective_and_ascii_safe(
        a in proptest::collection::vec(any::<u8>(), 0..48),
        b in proptest::collection::vec(any::<u8>(), 0..48),
        args_a in proptest::collection::vec("(\\\\PC| |\n|\u{202e}|\u{5d0}){0,10}", 0..5),
        args_b in proptest::collection::vec("(\\\\PC| |\n|\u{202e}|\u{5d0}){0,10}", 0..5),
    ) {
        let enc_a = crate::engine::byte_exact_bytes(&a);
        let enc_b = crate::engine::byte_exact_bytes(&b);
        prop_assert!(enc_a.starts_with('"') && enc_a.ends_with('"'));
        prop_assert!(enc_a.bytes().all(|byte| (0x20..=0x7E).contains(&byte)));
        prop_assert!(crate::engine::reads_left_to_right(&enc_a));
        prop_assert_eq!(enc_a == enc_b, a == b);

        let argv_a = crate::engine::byte_exact_argv("docker", &args_a);
        let argv_b = crate::engine::byte_exact_argv("docker", &args_b);
        prop_assert!(argv_a.bytes().all(|byte| (0x20..=0x7E).contains(&byte)));
        prop_assert!(crate::engine::reads_left_to_right(&argv_a));
        prop_assert_eq!(argv_a == argv_b, args_a == args_b);
    }

    /// D-21: MCP unattended apply eligibility holds iff `danger <= 8` and every
    /// actionable finding is `Action::Trash` (never `Shred` or `Command`).
    #[test]
    fn mcp_unattended_eligibility_forbids_non_trash_and_high_danger(
        danger in 0u8..=10,
        kinds in proptest::collection::vec(0u8..5, 0..8),
    ) {
        let findings: Vec<Finding> = kinds
            .iter()
            .enumerate()
            .map(|(idx, &kind)| match kind {
                0 => Finding::new(format!("t{idx}"), Some(PathBuf::from(format!("/tmp/t{idx}"))), 1, "n", 2, Action::Trash),
                1 => Finding::new(format!("s{idx}"), Some(PathBuf::from(format!("/tmp/s{idx}"))), 1, "n", 2, Action::Shred),
                2 => Finding::command(
                    format!("c{idx}"),
                    1,
                    "n",
                    4,
                    crate::report::CommandAuthority::DockerImagePrune {
                        host: "unix:///var/run/docker.sock".into(),
                    },
                ),
                3 => Finding::new(format!("i{idx}"), None, 0, "n", 0, Action::Info),
                _ => Finding::new(format!("n{idx}"), None, 0, "n", 0, Action::None),
            })
            .collect();
        let has_permanent = kinds.iter().any(|&k| k == 1 || k == 2);
        let expected = danger <= 8 && !has_permanent;
        prop_assert_eq!(crate::mcp::unattended_eligible(danger, &findings), expected);
    }

    /// D-20 / A-1: config ownership trust accepts only the current `euid` or root (`0`).
    #[test]
    fn config_owner_trust_accepts_only_euid_or_root(
        other in any::<u32>(),
        euid in any::<u32>(),
        pick in 0usize..3,
    ) {
        let owner = [other, euid, 0][pick];
        let expected = pick != 0 || other == euid || other == 0;
        prop_assert_eq!(crate::safety::config_owner_trusted(owner, euid), expected);
    }

    /// 0.24 / `248307d` / `7305e20`: porcelain v1 `-z --branch` requires a
    /// trailing NUL, a non-empty branch name after `## `, well-formed entries,
    /// and a non-empty original path for every rename/copy record.
    #[test]
    fn porcelain_status_requires_nonempty_branch_header_and_valid_entries(
        branch in "[a-zA-Z0-9._/-]{0,20}",
        records in proptest::collection::vec(
            (
                prop_oneof![
                    Just((b'M', b' ')),
                    Just((b' ', b'M')),
                    Just((b'?', b'?')),
                    Just((b'R', b' ')),
                    Just((b'C', b' ')),
                ],
                "[a-zA-Z0-9._/-]{1,16}",
                "[a-zA-Z0-9._/-]{0,16}",
            ),
            0..6,
        ),
        trailing_nul in any::<bool>(),
    ) {
        let mut raw = Vec::new();
        raw.extend_from_slice(b"## ");
        raw.extend_from_slice(branch.as_bytes());
        raw.push(0);
        let mut expected_valid = !branch.is_empty() && trailing_nul;
        for ((index_col, worktree_col), path, original) in &records {
            raw.push(*index_col);
            raw.push(*worktree_col);
            raw.push(b' ');
            raw.extend_from_slice(path.as_bytes());
            raw.push(0);
            if matches!(*index_col, b'R' | b'C') || matches!(*worktree_col, b'R' | b'C') {
                raw.extend_from_slice(original.as_bytes());
                raw.push(0);
                if original.is_empty() {
                    expected_valid = false;
                }
            }
        }
        if !trailing_nul {
            raw.pop();
        }
        let parsed = crate::ops::project::parse_porcelain_status_count(&raw);
        if expected_valid {
            prop_assert_eq!(parsed.ok(), Some(records.len()));
        } else {
            prop_assert!(parsed.is_err(), "accepted malformed porcelain status: {raw:?}");
        }
    }

    /// 0.24 / `7305e20`: `allocated_bytes_from_stat` returns exact `blocks * 512`
    /// or refuses negative/overflowing `st_blocks`.
    #[test]
    fn allocated_bytes_from_stat_matches_exact_blocks_or_refuses_overflow(
        blocks in prop_oneof![
            Just(i64::MIN),
            Just(-1i64),
            Just(0i64),
            Just(1i64),
            Just(i64::MAX / 512),
            Just((i64::MAX / 512) + 1),
            Just(i64::MAX),
            -1024i64..=1024 * 1024,
        ],
    ) {
        let mut stat: rustix::fs::Stat = sample_stat();
        stat.st_blocks = blocks;
        let result = crate::safety::allocated_bytes_from_stat(&stat, Path::new("/tmp/prop"));
        let expected = u64::try_from(blocks)
            .ok()
            .and_then(|unsigned| unsigned.checked_mul(512));
        prop_assert_eq!(result.ok(), expected);
    }

    /// 0.24 / `6ad7bda` / `248307d`: fast byte-prefix `tracked_ancestors_at_depth`
    /// matches the reference `Path::components()` implementation, and unioning
    /// index + HEAD preserves every committed ancestor even when index is empty
    /// or partial.
    #[test]
    fn tracked_ancestors_union_matches_reference_for_index_and_head(
        index_paths in proptest::collection::vec(
            prop_oneof![
                "[a-z]{1,4}/[a-z]{1,4}/[a-z]{1,4}",
                "[a-z]{1,4}/./[a-z]{1,4}",
                "[a-z]{1,4}//[a-z]{1,4}",
                "[a-z]{1,4}",
                "/abs/[a-z]{1,4}",
            ],
            0..12,
        ),
        head_paths in proptest::collection::vec("[a-z]{1,4}/[a-z]{1,4}/[a-z]{1,4}", 0..12),
        depth in 0usize..=4,
    ) {
        let mut listed = Vec::new();
        for path in index_paths.iter().chain(head_paths.iter()) {
            listed.extend_from_slice(path.as_bytes());
            listed.push(0);
        }
        let actual = crate::ops::project::tracked_ancestors_at_depth(&listed, depth);
        let mut expected = std::collections::HashSet::new();
        if depth > 0 {
            for entry in listed.split(|byte| *byte == 0) {
                let path = Path::new(OsStr::from_bytes(entry));
                if path.components().count() > depth {
                    expected.insert(path.components().take(depth).collect::<PathBuf>());
                }
            }
        }
        prop_assert_eq!(&actual, &expected);

        let head_only_bytes: Vec<u8> = head_paths
            .iter()
            .flat_map(|path| path.as_bytes().iter().copied().chain(std::iter::once(0)))
            .collect();
        let head_expected = crate::ops::project::tracked_ancestors_at_depth(&head_only_bytes, depth);
        prop_assert!(head_expected.is_subset(&actual));
    }

    /// 0.24: locale detection honors `DEVTRIM_LANG > LC_ALL > LC_MESSAGES > LANG`
    /// and normalizes BCP-47/POSIX spellings into `EnUs` / `PtBr`.
    #[test]
    fn locale_detection_precedence_and_normalization(
        devtrim_lang in prop_oneof![Just(None), Just(Some("")), Just(Some("fr_FR.UTF-8")), Just(Some("pt-BR")), Just(Some("pt_BR.UTF-8")), Just(Some("en_US.UTF-8")), Just(Some("C"))],
        lc_all in prop_oneof![Just(None), Just(Some("pt_PT@euro")), Just(Some("en-GB")), Just(Some("POSIX")), Just(Some("de_DE"))],
        lc_messages in prop_oneof![Just(None), Just(Some("pt")), Just(Some("en")), Just(Some("es_ES"))],
        lang in prop_oneof![Just(None), Just(Some("pt_BR.UTF-8")), Just(Some("en_US.UTF-8")), Just(Some("ja_JP"))],
    ) {
        use crate::i18n::Locale;
        use std::ffi::OsString;
        let lookup = |key: &str| match key {
            "DEVTRIM_LANG" => devtrim_lang.map(OsString::from),
            "LC_ALL" => lc_all.map(OsString::from),
            "LC_MESSAGES" => lc_messages.map(OsString::from),
            "LANG" => lang.map(OsString::from),
            _ => None,
        };
        let expected = [devtrim_lang, lc_all, lc_messages, lang]
            .into_iter()
            .flatten()
            .find_map(Locale::parse)
            .unwrap_or(Locale::EnUs);
        prop_assert_eq!(Locale::from_env_lookup(lookup), expected);
    }

    /// 0.27: `liveness::is_version` accepts only three ASCII digit segments with
    /// an optional non-empty `-prerelease` suffix (Claude Code binary names).
    #[test]
    fn liveness_is_version_matches_three_part_semver_grammar(
        major in "[0-9]{0,4}",
        minor in "[0-9]{0,4}",
        patch in "[0-9]{0,4}",
        extra in prop_oneof![Just(""), Just(".1"), Just("-beta.1"), Just("-"), Just("x")],
    ) {
        let candidate = format!("{major}.{minor}.{patch}{extra}");
        let valid_num = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        let expected = valid_num(&major)
            && valid_num(&minor)
            && valid_num(&patch)
            && (extra.is_empty() || extra == "-beta.1");
        prop_assert_eq!(
            crate::liveness::is_version(&candidate),
            expected,
            "candidate={:?}",
            candidate
        );
    }

    /// 0.27 (D-48): `started_jar_args` never reads `-jar` after a main class,
    /// `--`, `-m`, `--module`, or as the value of a JVM option that consumes
    /// its next argument, while finding `-jar <target>` after known JVM flags,
    /// `--enable-native-access <module>`, and unlisted `--long-option <value>`.
    #[test]
    fn liveness_started_jar_stops_at_non_option_boundaries(
        prefix in proptest::collection::vec(
            prop_oneof![Just("-Xmx256m"), Just("-Dfoo=bar"), Just("--enable-preview"), Just("--disable-@files")],
            0..4,
        ),
        value_flag in prop_oneof![
            Just("-cp"),
            Just("-classpath"),
            Just("--class-path"),
            Just("-p"),
            Just("--module-path"),
            Just("--enable-native-access"),
            Just("--future-flag"),
        ],
        stopper in prop_oneof![Just("MyMain"), Just("--"), Just("-m"), Just("--module"), Just("--module=m/C")],
        target in "[a-zA-Z0-9._-]{1,12}\\.jar",
    ) {
        use std::ffi::OsStr;
        let mut with_flag = vec!["java"];
        with_flag.extend(prefix.iter().copied());
        with_flag.push(value_flag);
        with_flag.push("ALL-UNNAMED");
        with_flag.push("-jar");
        with_flag.push(&target);
        with_flag.push("-v");
        let found = crate::liveness::started_jar_args(with_flag.iter().copied().map(OsStr::new));
        prop_assert_eq!(found, Some(Path::new(&target)));

        let mut stopped = vec!["java"];
        stopped.extend(prefix.iter().copied());
        stopped.push(stopper);
        stopped.push("-jar");
        stopped.push(&target);
        prop_assert_eq!(
            crate::liveness::started_jar_args(stopped.iter().copied().map(OsStr::new)),
            None
        );

        // An unexpanded @argfile (standalone or as an option value) may end with a
        // value-taking option, so visible -jar stays matched.
        let with_argfile = ["java", "@opts", "ALL-UNNAMED", "-jar", &target];
        prop_assert_eq!(
            crate::liveness::started_jar_args(with_argfile.iter().copied().map(OsStr::new)),
            Some(Path::new(&target))
        );
        let value_argfile = ["java", "-cp", "@opts", "ALL-UNNAMED", "-jar", &target];
        prop_assert_eq!(
            crate::liveness::started_jar_args(value_argfile.iter().copied().map(OsStr::new)),
            Some(Path::new(&target))
        );
        let swallowed_after_argfile = ["java", "@opts", "-cp", "-jar", &target];
        prop_assert_eq!(
            crate::liveness::started_jar_args(
                swallowed_after_argfile.iter().copied().map(OsStr::new)
            ),
            Some(Path::new(&target))
        );
        let disabled_long_at = [
            "java",
            "--disable-@files",
            "--future-opt",
            "@val",
            "-jar",
            &target,
        ];
        prop_assert_eq!(
            crate::liveness::started_jar_args(disabled_long_at.iter().copied().map(OsStr::new)),
            Some(Path::new(&target))
        );
        let disabled_argfile = ["java", "--disable-@files", "@opts", "-jar", &target];
        prop_assert_eq!(
            crate::liveness::started_jar_args(disabled_argfile.iter().copied().map(OsStr::new)),
            None
        );

        let mut consumed = vec!["java"];
        consumed.push(value_flag);
        consumed.push("-jar");
        consumed.push("Main");
        let expected_consumed = if value_flag == "--future-flag" {
            // Unlisted `--long-option` leaves a following `-jar` intact (fail closed).
            Some(Path::new("Main"))
        } else {
            None
        };
        prop_assert_eq!(
            crate::liveness::started_jar_args(consumed.iter().copied().map(OsStr::new)),
            expected_consumed
        );
    }

    /// 0.27: `names_gradle_args` matches independent contract-classified Gradle
    /// invocations and rejects look-alike non-Gradle invocations.
    #[test]
    fn liveness_names_gradle_matches_exact_markers(
        dir in "[a-z]{0,8}",
        case in prop_oneof![
            Just(("gradle-wrapper.jar", "-Dother=1", true)),
            Just(("GRADLE-WRAPPER.JAR", "-Dother=1", true)),
            Just(("wrapper.jar", "-Dorg.gradle.appname=gradlew", true)),
            Just(("app.jar", "org.gradle.launcher.Main", true)),
            Just(("my-gradle-wrapper.jar", "-Dother=1", false)),
            Just(("gradle-wrapper.jar.bak", "-Dother=1", false)),
            Just(("app.jar", "-Dorg.example.gradle=1", false)),
            Just(("app.jar", "-Dapp=gradle", false)),
        ],
    ) {
        use std::ffi::OsStr;
        let (stem, flag, expected) = case;
        let jar_path = if dir.is_empty() {
            stem.to_owned()
        } else {
            format!("{dir}/{stem}")
        };
        let args = ["java", flag, &jar_path];
        prop_assert_eq!(
            crate::liveness::names_gradle_args(args.iter().copied().map(OsStr::new)),
            expected,
            "args={:?}",
            args
        );
    }

    /// 0.27: `processes::parse_command_line` roundtrips valid `KERN_PROCARGS2`
    /// blocks, never panics on arbitrary bytes, and refuses counts exceeding
    /// available strings as well as unterminated paths or arguments.
    #[test]
    fn processes_parse_command_line_roundtrips_and_rejects_short_blocks(
        path in "[a-z/]{1,16}",
        args in proptest::collection::vec("[a-zA-Z0-9._-]{1,10}", 0..6),
        padding in 0usize..5,
        raw in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        let mut block = Vec::new();
        let count = i32::try_from(args.len()).unwrap_or(0);
        block.extend_from_slice(&count.to_ne_bytes());
        block.extend_from_slice(path.as_bytes());
        block.push(0);
        block.extend(std::iter::repeat_n(0_u8, padding));
        for argument in &args {
            block.extend_from_slice(argument.as_bytes());
            block.push(0);
        }
        block.extend_from_slice(b"ENV=1\0");
        let parsed = processes::parse_command_line(&block).expect("valid block parses");
        prop_assert_eq!(parsed.path, Path::new(&path));
        let got_args: Vec<String> = parsed
            .arguments
            .iter()
            .map(|value| value.to_string_lossy().into_owned())
            .collect();
        prop_assert_eq!(&got_args, &args);

        let mut short = Vec::new();
        short.extend_from_slice(&(count + 1).to_ne_bytes());
        short.extend_from_slice(path.as_bytes());
        short.push(0);
        for argument in &args {
            short.extend_from_slice(argument.as_bytes());
            short.push(0);
        }
        prop_assert!(processes::parse_command_line(&short).is_err());

        // Unterminated path (count = 0) and unterminated final argument must fail.
        let mut unterminated_path = Vec::new();
        unterminated_path.extend_from_slice(&0_i32.to_ne_bytes());
        unterminated_path.extend_from_slice(path.as_bytes());
        prop_assert!(processes::parse_command_line(&unterminated_path).is_err());

        if !args.is_empty() {
            let mut unterminated_arg = Vec::new();
            unterminated_arg.extend_from_slice(&count.to_ne_bytes());
            unterminated_arg.extend_from_slice(path.as_bytes());
            unterminated_arg.push(0);
            for argument in &args {
                unterminated_arg.extend_from_slice(argument.as_bytes());
                unterminated_arg.push(0);
            }
            unterminated_arg.pop();
            prop_assert!(processes::parse_command_line(&unterminated_arg).is_err());
        }

        // Arbitrary byte slices must never panic; if Ok, arg count matches header.
        if let Ok(other) = processes::parse_command_line(&raw) {
            let header = raw
                .first_chunk::<4>()
                .map(|bytes| i32::from_ne_bytes(*bytes));
            prop_assert_eq!(
                header.and_then(|value| usize::try_from(value).ok()),
                Some(other.arguments.len())
            );
        }
    }
}

fn sample_stat() -> rustix::fs::Stat {
    // Obtain a real kernel-initialized `Stat` without any `unsafe` block
    // (`unsafe_code = "forbid"` at crate root).
    let file = std::fs::File::open("/dev/null").expect("open /dev/null");
    rustix::fs::fstat(file).expect("fstat /dev/null")
}
