use anyrig_types::sample::{Gpu, Sample, Sampled};

use super::*;
use crate::{
    measure::{Measure, length, rhythm, unseen},
    samples::RunSamples,
};

const BEGIN: &str = "2026-12-01T18:10:00Z";

/// A run that began then, with samples at these seconds. It ended after so many of them.
fn sampled(rig: &Rig, begin: &str, ended: Option<i64>, step: u32, seconds: &[u32]) -> RecordId {
    let from = at(begin);
    let server = rig.server("build", begin, "2026-12-01T22:00:00Z", None);
    let run = rig.write(
        "tests",
        begin,
        Body::Run(Run {
            ended_at: ended.map(|seconds| from + SignedDuration::from_secs(seconds)),
            sampled: Some(Sampled {
                from,
                step,
                cores: Some(4),
                memory: 8_000_000_000,
                is_of_the_host: false,
                gpus: Some(1),
                gpu_memory: Some(16_000_000_000),
            }),
            ..Run::new(server, vec!["make".to_owned()])
        }),
    );
    let one = |second: &u32| Sample {
        second: *second,
        seen: step,
        cpu: 100 * (second % 3),
        memory: 1_000_000_000 * u64::from(second % 5),
        received: Some(0),
        sent: Some(5000),
        gpu: (second.is_multiple_of(2)).then_some(Gpu {
            busy: 55,
            memory: 7,
        }),
        ..Sample::default()
    };
    let samples: Vec<_> = seconds.iter().map(one).collect();
    let store = Store::open(rig.inventory.home()).expect("a database");
    let written = store.write(|write| write.add_samples(&run, &samples));
    written.expect("written");
    run
}

fn gaps(all: &RunSamples) -> Vec<(u32, u32)> {
    let gaps = all.gaps.iter().map(|gap| (gap.after_second, gap.seconds));
    gaps.collect()
}

#[test]
fn a_time_that_nobody_saw_is_a_gap_also_at_the_end_and_never_a_number() {
    let rig = Rig::new("");
    let read = |ended, step, seconds: &[u32]| {
        let run = sampled(&rig, BEGIN, ended, step, seconds);
        rig.inventory.samples(Some(&run), None).expect("read")
    };
    let all = read(Some(100), 1, &[1, 2, 3, 10, 11]);
    assert_eq!(all.samples.len(), 5);
    assert_eq!(gaps(&all), [(3, 6), (11, 89)]);
    assert_eq!(all.gaps[0].from, at("2026-12-01T18:10:03Z"));
    assert_eq!(all.gaps[0].to, at("2026-12-01T18:10:09Z"));
    // Its last word may come a moment after the last sample, and one that still runs has no end yet.
    assert_eq!(gaps(&read(Some(14), 1, &[8, 9, 10])), []);
    assert_eq!(gaps(&read(None, 1, &[1, 2, 3])), []);
    // With a longer step a gap is longer too.
    assert_eq!(gaps(&read(Some(40), 8, &[8, 16, 24])), []);
    assert_eq!(gaps(&read(Some(80), 8, &[8, 16, 40])), [(16, 16), (40, 40)]);
}

#[test]
fn the_figures_count_what_was_seen() {
    let rig = Rig::new("");
    let run = sampled(&rig, BEGIN, Some(3), 1, &[1, 2, 3]);
    let all = rig.inventory.samples(Some(&run), None).expect("read");
    let summary = all.summary.expect("some samples");
    let text = |one: Measure| {
        let [average, highest] = one.figures(&summary).expect("known");
        [average, highest, one.limit(&all)]
    };
    assert_eq!(text(Measure::Cpu), ["10 %", "20 %", "of 4 cores"]);
    assert_eq!(text(Measure::Memory), ["2.0 GB", "3.0 GB", "of 8.0 GB"]);
    assert_eq!(text(Measure::Sent), ["5.0 kB/s", "5.0 kB/s", ""]);
    // Only one of the three had a word of the GPU.
    assert_eq!(text(Measure::Gpu), ["5.5 %", "5.5 %", "of 1 GPU"]);
    assert_eq!(Measure::Gpu.of(&all.samples[0]), None);
    assert_eq!(Measure::Gpu.of(&all.samples[1]), Some(5.5));
    assert_eq!(rhythm(&all), "3 samples, one a second");
    // It never said what its disks do, and that is no zero.
    assert_eq!(Measure::DiskRead.figures(&summary), None);
    assert_eq!(
        all.not_known,
        ["It does not say what its disks read and write."]
    );
}

#[test]
fn a_drawing_gets_as_many_as_it_can_show_and_keeps_the_gap() {
    let rig = Rig::new("");
    let seconds: Vec<u32> = (1..=1000).chain(1501..=2000).collect();
    let run = sampled(&rig, BEGIN, Some(2000), 1, &seconds);
    let all = rig.inventory.samples(Some(&run), Some(100)).expect("read");
    assert_eq!((all.step_seconds, all.samples.len()), (16, 95));
    assert_eq!(gaps(&all), [(1008, 480)]);
    assert_eq!(rhythm(&all), "95 samples, one for 16s");
    let whole = rig.inventory.samples(Some(&run), None).expect("read");
    assert_eq!(whole.samples.len(), 1500);
    // Every face names the same average and the same highest number, whatever it can draw.
    assert_eq!(whole.summary, all.summary);
}

#[test]
fn a_chart_has_a_gap_where_nobody_saw_and_never_a_number() {
    let rig = Rig::new("");
    // The CPU is at 0, 10 and 20 percent in turn, and the memory at 0 to 4 GB.
    let run = sampled(&rig, BEGIN, Some(40), 1, &[1, 2, 3, 4, 5, 6, 10, 11, 12]);
    let all = rig.inventory.samples(Some(&run), None).expect("read");
    assert_eq!(length(&all), 40);
    assert_eq!(unseen(&all).as_deref(), Some("31s, in 2 gaps"));
    let cpu = Measure::Cpu.columns(&all, 40);
    let seen: Vec<_> = (0..40).filter(|at| cpu[*at].is_some()).collect();
    assert_eq!(seen, [0, 1, 2, 3, 4, 5, 9, 10, 11]);
    assert_eq!(cpu[..3], [Some(10.0), Some(20.0), Some(0.0)]);
    // More columns than seconds repeat a number, and make none up between two.
    let wide = Measure::Cpu.columns(&all, 80);
    assert_eq!(wide[..4], [Some(10.0), Some(10.0), Some(20.0), Some(20.0)]);
    // With fewer there is the average of a rate and the most of what is in use. A part with a gap in it is one,
    // also when most of it was seen.
    let few = [Measure::Cpu, Measure::Memory].map(|one| one.columns(&all, 8));
    assert_eq!(few[0][0], Some(12.0));
    assert_eq!(few[1][0], Some(4e9));
    assert_eq!(few[0][1..], [None; 7]);
    // Only every second sample had a word of the GPU.
    assert_eq!(Measure::Gpu.columns(&all, 40)[..2], [None, Some(5.5)]);
}

#[test]
fn a_chart_ends_at_what_there_can_be_or_at_a_round_number() {
    let rig = Rig::new("");
    let run = sampled(&rig, BEGIN, Some(3), 1, &[1, 2, 3]);
    let mut all = rig.inventory.samples(Some(&run), None).expect("read");
    let top = |one: Measure, all: &RunSamples| one.text(one.top(all));
    assert_eq!(top(Measure::Cpu, &all), "100 %");
    assert_eq!(top(Measure::Memory, &all), "8.0 GB");
    assert_eq!(top(Measure::Sent, &all), "5.0 kB/s");
    assert_eq!(top(Measure::Received, &all), "1.0 kB/s");
    all.samples[1].sent_bytes_per_second = Some(5001);
    assert_eq!(top(Measure::Sent, &all), "10.0 kB/s");
    assert_eq!(unseen(&all), None);
}

#[test]
fn without_an_id_it_is_the_last_run_that_has_some() {
    let rig = Rig::new("");
    let none = rig.inventory.samples(None, None).expect_err("none yet");
    assert_eq!(none.cause, Cause::NotFound);
    let last = sampled(&rig, "2026-12-01T18:30:00Z", None, 1, &[1]);
    sampled(&rig, BEGIN, None, 1, &[1]);
    let server = rig.server(
        "later",
        "2026-12-01T18:40:00Z",
        "2026-12-01T22:00:00Z",
        None,
    );
    let without = rig.write(
        "tests",
        "2026-12-01T18:50:00Z",
        Body::Run(Run::new(server.clone(), vec!["make".to_owned()])),
    );
    let found = rig.inventory.samples(None, None).expect("read");
    assert_eq!(
        (found.run, found.server_name.as_deref()),
        (last, Some("build"))
    );
    for (id, says) in [(&without, "has no samples"), (&server, "no run")] {
        let refusal = rig.inventory.samples(Some(id), None).expect_err("none");
        assert_eq!(refusal.cause, Cause::NotFound);
        assert!(refusal.message.contains(says), "{refusal:?}");
    }
    let is_sampled: Vec<_> = rig.read().runs.iter().map(|run| run.is_sampled).collect();
    assert_eq!(is_sampled, [false, true, true]);
}
