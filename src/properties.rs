//! Properties distilled from devtrim's fixed bugs (`docs/bug-properties.md`).
//!
//! Each property states, over generated inputs, the invariant one `fix` commit
//! restored, and each was run red against that commit's pre-fix logic before
//! it was kept. Only fixes whose logic is a pure function are here; the
//! filesystem, process and race fixes are covered by their own tests, evals
//! and planted cases.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

use proptest::prelude::*;
use proptest::test_runner::{Config as ProptestConfig, RngSeed};
use ratatui::style::Style;
use ratatui::text::Span;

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
        fields.extend(
            [
                "10".to_string(),
                "0".into(),
                interface.ibytes.to_string(),
                "20".into(),
                "0".into(),
                interface.obytes.to_string(),
                "0".into(),
            ]
            .into_iter(),
        );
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

/// How `lsof -F n` displays a name: a backslash and the named control bytes
/// as C escapes, other control bytes as `^X`, bytes past ASCII as `\xHH`.
fn lsof_display(name: &[u8]) -> Vec<u8> {
    let mut shown = Vec::new();
    for &byte in name {
        match byte {
            b'\\' => shown.extend_from_slice(b"\\\\"),
            b'\n' => shown.extend_from_slice(b"\\n"),
            b'\t' => shown.extend_from_slice(b"\\t"),
            b'\r' => shown.extend_from_slice(b"\\r"),
            0x08 => shown.extend_from_slice(b"\\b"),
            0x0c => shown.extend_from_slice(b"\\f"),
            0x00..=0x1f => shown.extend_from_slice(&[b'^', byte + 0x40]),
            0x7f => shown.extend_from_slice(b"^?"),
            0x20..=0x7e => shown.push(byte),
            _ => shown.extend_from_slice(format!("\\x{byte:02x}").as_bytes()),
        }
    }
    shown
}

fn lsof_name_byte() -> impl Strategy<Value = u8> {
    prop_oneof![
        6 => 0x20u8..=0x7e,
        1 => Just(b'\\'),
        1 => Just(b'^'),
        1 => prop_oneof![Just(b'\n'), Just(b'\t'), Just(b'\r'), Just(0x08u8), Just(0x0cu8)],
        1 => 0x00u8..0x20,
        1 => 0x80u8..=0xff,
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

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 256,
        failure_persistence: None,
        rng_seed: RngSeed::Fixed(0xB06_F1C5),
        ..ProptestConfig::default()
    })]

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

    /// 728ec4f: build-process working directories were taken as lsof printed
    /// them, so a directory with an escaped byte never matched its repository.
    /// Every name lsof displays decodes back to its bytes, unless the display
    /// holds `^X`, which lsof prints for a control byte and a literal caret
    /// alike and which must refuse.
    #[test]
    fn lsof_names_decode_to_their_bytes_or_refuse(
        name in proptest::collection::vec(lsof_name_byte(), 0..24),
    ) {
        let shown = lsof_display(&name);
        let ambiguous = shown
            .windows(2)
            .any(|pair| pair[0] == b'^' && matches!(pair[1], b'@'..=b'_' | b'?'));
        let decoded = crate::safety::decode_lsof_name(&shown);
        if ambiguous {
            prop_assert!(decoded.is_err(), "took the ambiguous {:?} literally", String::from_utf8_lossy(&shown));
        } else {
            let decoded = decoded.map_err(|error| TestCaseError::fail(format!("{error:#}")))?;
            prop_assert_eq!(decoded, name);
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
        let devices = sizes
            .iter()
            .enumerate()
            .map(|(index, size)| {
                format!(
                    r#"{{"udid":"DEV-{index}","isAvailable":true,"name":"iPhone","dataPathSize":{size}}}"#
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let output = format!(r#"{{"devices":{{"runtime":[{devices}]}}}}"#);
        let home = PathBuf::from("/nonexistent-devtrim-properties/home");
        let ctx = crate::safety::Ctx::for_test(home.clone());
        let root = home.join("Library/Developer/CoreSimulator/Devices");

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
}
