use super::*;

/// A reading of a server that says all of it.
const PLAIN: &str = "s 5400.25 1000 0 500 90000 200 0 50 10 12000000 8 16 5000 7000";

fn size(text: &str) -> Size {
    match Word::of(text) {
        Some(Word::Size(size)) => size,
        other => panic!("{text}: {other:?}"),
    }
}

fn counts(text: &str) -> Counts {
    match Word::of(text) {
        Some(Word::Counts(counts, _)) => counts,
        other => panic!("{text}: {other:?}"),
    }
}

#[test]
fn a_plain_server_is_read_whole() {
    let (size, counts) = (size("h 4 16000000 whole"), counts(PLAIN));
    assert_eq!(
        (size.cores(), size.memory()),
        (Some(4), 16_384_000_000),
        "{size:?}"
    );
    assert_eq!(counts.at, 540_025);
    let cpu = Cpu {
        busy: 1550,
        all: 91_760,
    };
    assert_eq!(counts.cpu(&size), Some(cpu));
    assert_eq!(counts.used(&size), Some(4_096_000_000));
    assert_eq!(
        (counts.disk_read, counts.disk_written),
        (Some(4096), Some(8192))
    );
    assert_eq!((counts.received, counts.sent), (Some(5000), Some(7000)));
}

#[test]
fn a_container_shows_its_own_share_and_never_the_host() {
    let counts = counts(
        &PLAIN
            .replace("5400.25", "1000.00")
            .replace("7000", "7000 5000000 3000 1000"),
    );
    // Two cores for 1000 seconds, of which it worked 5.
    let own = |busy, all| Some(Cpu { busy, all });
    let two = size("h 64 16000000 200000 100000 64 8000");
    assert_eq!((two.cores(), two.memory()), (Some(2), 8000));
    assert_eq!(counts.cpu(&two), own(5_000_000, 2_000_000_000));
    assert_eq!(counts.used(&two), Some(2000));
    // It is tied to one core, although its limit is higher, and nothing limits its memory.
    let one = size("h 64 16000000 200000 100000 1 max");
    assert_eq!((one.cores(), one.memory()), (Some(1), 16_384_000_000));
    assert_eq!(counts.cpu(&one), own(5_000_000, 1_000_000_000));
    // Half a core counts as one, and its work as a share of the half.
    let half = size("h 64 16000000 50000 100000 64 8000");
    assert_eq!(half.cores(), Some(1));
    assert_eq!(counts.cpu(&half), own(5_000_000, 500_000_000));
    let unread = size("h 64 16000000 unread");
    assert!(unread.is_of_the_host() && !two.is_of_the_host());
}

#[test]
fn what_a_server_does_not_count_is_no_zero() {
    let none = counts("s 1.00 1 1 1 1 1 1 1 1 1 - - - -");
    assert_eq!((none.disk_read, none.received), (None, None));
    let container = counts("s 1.00 1 1 1 1 1 1 1 1 1 - - - - - - 0");
    let size = size("h 4 100 max 100000 0 max");
    assert_eq!((container.cpu(&size), container.used(&size)), (None, None));
}

#[test]
fn no_gpu_and_a_gpu_that_says_nothing_are_two_answers() {
    let said = |text: &str| Word::of(text);
    assert_eq!(said("g none"), Some(Word::Gpus(Gpus::None)));
    assert_eq!(said("g asked"), Some(Word::Gpus(Gpus::Asked)));
    for unread in [
        "g unread",
        "g 0, [N/A], 1000, 8000",
        "g 0, 50, 1000",
        "g NVIDIA-SMI has failed because it could not communicate with the driver",
    ] {
        assert_eq!(said(unread), Some(Word::Gpus(Gpus::Unread)), "{unread}");
    }
    let one = OneGpu {
        busy: 50,
        used: 1000 * KIB * KIB,
        total: 8000 * KIB * KIB,
    };
    assert_eq!(said("g 63, 50, 1000, 8000"), Some(Word::Gpu(63, one)));
    for wrong in ["g 64, 50, 1, 1", "g 0, 101, 1, 1", "g -1, 1, 1, 1"] {
        assert_eq!(said(wrong), None, "{wrong}");
    }
}

/// Sums and products are made of these numbers later, so what no server can have is no answer at all.
#[test]
fn what_no_server_says_is_not_read() {
    let huge = u64::MAX.to_string();
    let many = format!("s 1.00{}", format!(" {huge}").repeat(13));
    for wrong in [
        "",
        "s",
        "h 4",
        "h 4 100",
        "h 4 x whole",
        "h 4 100 part",
        "h 9000 100 whole",
        "h 4294967295 100 whole",
        "h 4 9999999999999 whole",
        "h 4 100 200000 0 4 max",
        "h 4 100 200000 100000 9000 max",
        "h 4 100 -5 100000 4 max",
        "s 1.00 1 2 3",
        "s 1 1 1 1 1 1 1 1 1 1 1 1 1 1",
        "s 1.0 1 1 1 1 1 1 1 1 1 1 1 1 1",
        "s 1.00 1 1 1 1 1 1 1 1 1 1 1 1 -1",
        "s 1.00 1 1 1 1 1 1 1 1 1 1 1 1 1 1",
        "s 1.00 - 1 1 1 1 1 1 1 1 1 1 1 1",
        "s 1.00 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1 x",
        "s 99999999999.00 1 1 1 1 1 1 1 1 1 1 1 1 1",
        "s 1.00 1 1 1 1 1 1 1 1 1 1 1 1 1\u{1b}[2J",
        "x 1 2 3",
        &many,
    ] {
        assert_eq!(Word::of(wrong), None, "{wrong:?}");
    }
    // The most that is read still fits into every sum.
    let most = size("h 8192 1099511627776 max 1 8192 max");
    assert_eq!(most.cores(), Some(8192));
    let long = counts("s 4294967295.99 1 0 0 1 0 0 0 0 1 - - - - 1 1 1");
    assert!(long.cpu(&most).is_none_or(|cpu| cpu.all > 0));
    // A kernel that names no single core leaves it not known.
    assert_eq!(size("h 0 5 whole").cores(), None);
}
