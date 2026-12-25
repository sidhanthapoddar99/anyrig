use anyrig_types::{
    id::RecordId,
    money::Usd,
    server::{Account, Capacity},
    specs::{Gpus, Specs},
};
use jiff::Timestamp;

use super::*;

/// An hour alone on 16 cores and 64 GiB, seen whole. It used 3 cores and 8 GiB.
pub(crate) fn used() -> RunUse {
    let id = |last| RecordId::from_parts(1, [last; 10]);
    RunUse {
        run: id(1),
        server: id(2),
        project: None,
        command: vec!["train".to_owned()],
        started_at: Timestamp::UNIX_EPOCH,
        ended_at: Timestamp::from_second(3600).expect("a time"),
        seconds: 3600,
        seconds_seen: 3600,
        every_second: true,
        alone: true,
        cores_mean: Some(2000),
        cores_p95: Some(3000),
        cores_peak: Some(9000),
        cpu_full_seconds: Some(0),
        memory_peak_mib: Some(8 * 1024),
        gpus: Some(0),
        gpu_mean: None,
        gpu_p95: None,
        gpu_memory_peak_mib: None,
        net_in: None,
        net_out: None,
        disk_written: None,
        machine: Specs {
            cpus: Some(16),
            memory_mib: Some(64 * 1024),
            gpus: Some(Gpus::NONE),
            arch: None,
        },
        account: Account {
            provider: "fake".to_owned(),
            profile: "work".to_owned(),
            account_id: "1".to_owned(),
        },
        region: Some("r1".to_owned()),
        server_type: Some("large".to_owned()),
        capacity: Some(Capacity::OnDemand),
        price_per_hour: Some(Usd::from_micros(680_000)),
        own_price: None,
        cost: Some(Usd::from_micros(680_000)),
    }
}

#[test]
fn a_run_that_used_a_quarter_needs_less_with_room_on_top() {
    let fit = fit(&used());
    assert_eq!(fit.verdict, Verdict::Smaller);
    let needs = Needs {
        cpus: 4,
        memory_mib: 10 * 1024,
        gpus: 0,
    };
    assert_eq!(fit.needs, Some(needs));
}

#[test]
fn a_full_machine_is_never_made_smaller() {
    let full = RunUse {
        cores_p95: Some(15_900),
        memory_peak_mib: Some(1024),
        ..used()
    };
    let its = fit(&full);
    assert_eq!((its.verdict, its.cpu_full), (Verdict::Bigger, true));
    assert_eq!(its.needs.expect("known").cpus, 32);
    // A look now and then is enough to see that.
    let every_second = false;
    let full = RunUse {
        every_second,
        ..full
    };
    assert_eq!(fit(&full).verdict, Verdict::Bigger);
    let memory = RunUse {
        memory_peak_mib: Some(60 * 1024),
        ..used()
    };
    assert_eq!(fit(&memory).verdict, Verdict::Bigger);
}

#[test]
fn what_nobody_saw_gives_no_advice() {
    let nobody = |used: RunUse| {
        let fit = fit(&used);
        assert_eq!((fit.verdict, fit.needs), (Verdict::CannotTell, None));
        assert!(!fit.not_known.is_empty());
    };
    nobody(RunUse {
        seconds: 120,
        seconds_seen: 120,
        ..used()
    });
    nobody(RunUse {
        seconds_seen: 3000,
        ..used()
    });
    nobody(RunUse {
        alone: false,
        ..used()
    });
    nobody(RunUse {
        every_second: false,
        ..used()
    });
    nobody(RunUse {
        machine: Specs::default(),
        ..used()
    });
    // A GPU that nobody could read is never taken away.
    let gpus = Some(Gpus {
        count: 2,
        model: None,
        memory_mib: Some(1024),
    });
    let unread = RunUse {
        gpus: Some(2),
        machine: Specs {
            gpus,
            ..used().machine
        },
        ..used()
    };
    let its = fit(&unread);
    assert_eq!(its.needs.expect("known").gpus, 2);
    assert_eq!(its.not_known.len(), 1);
    let idle = RunUse {
        gpu_p95: Some(0),
        gpu_memory_peak_mib: Some(10),
        ..unread
    };
    assert_eq!(fit(&idle).needs.expect("known").gpus, 0);
}
