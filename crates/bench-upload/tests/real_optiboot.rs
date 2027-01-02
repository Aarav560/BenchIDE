//! The Uno uploader with its real waiting times against the real bootloader program.

mod uno;

use bench_ports::{PortManager, Session};
use bench_upload::{Report, UnoUploader, UploadError, Uploader};
use uno::{Uno, World};

fn image(length: usize, seed: u32) -> Vec<u8> {
    (0..length as u32)
        .map(|i| (i.wrapping_mul(2_654_435_761).wrapping_add(seed) >> 11) as u8)
        .collect()
}

fn upload(board: &Uno, session: &Session, new: &[u8], old: Option<&[u8]>) -> Result<Report, UploadError> {
    let result = UnoUploader::new(new.to_vec(), old.map(<[u8]>::to_vec))?.upload(session, &mut |_| {});
    if result.is_ok() {
        board.with(|c| assert!(c.flash.starts_with(new), "reported success with wrong flash"));
    }
    result
}

/// Every mix of a slow or quick start, slow or quick USB, and a sketch that prints or not.
#[test]
fn the_first_try_works_on_every_board() {
    let mut worlds = Vec::new();
    for start in [1, 5, 20, 35, 50, 65, 80] {
        for (out, back) in [(1, 1), (1, 4), (3, 16), (8, 2)] {
            for (blinks, chatty) in [(true, false), (true, true), (false, false), (false, true)] {
                worlds.push(World {
                    start,
                    out,
                    back,
                    blinks,
                    chatty,
                });
            }
        }
    }
    let results: Vec<(World, String)> = std::thread::scope(|s| {
        let runs: Vec<_> = worlds
            .iter()
            .map(|w| {
                s.spawn(move || {
                    let board = Uno::new(*w);
                    // Serial stays open and is read between the uploads, as in the app.
                    let session = PortManager::new(board.clone()).open("COM3", 9600).unwrap();
                    let _serial = session.subscribe(1 << 16);
                    let (old, mut new) = (image(1500, 1), image(1500, 1));
                    new[700] ^= 1;
                    let mut said = String::new();
                    for (new, old) in [(&old, None), (&new, Some(&old)), (&old, Some(&new))] {
                        let result = upload(&board, &session, new, old.map(Vec::as_slice));
                        match result {
                            Ok(r) if r.reconnects == 0 => {}
                            Ok(r) => said += &format!("{} more tries; ", r.reconnects),
                            Err(e) => said += &format!("FAILED {e}; "),
                        }
                    }
                    board.with(|c| {
                        if !said.is_empty() {
                            said += &format!("({} bytes lost, left the bootloader {} times)", c.lost, c.quits);
                        }
                    });
                    (*w, said)
                })
            })
            .collect();
        runs.into_iter().map(|r| r.join().unwrap()).collect()
    });
    let bad: Vec<String> = results
        .iter()
        .filter(|(_, said)| !said.is_empty())
        .map(|(w, said)| format!("{w:?}: {said}"))
        .collect();
    assert!(
        bad.is_empty(),
        "{} of {} worlds:\n{}",
        bad.len(),
        worlds.len(),
        bad.join("\n")
    );
}

/// Another program flashed the board meanwhile, so the guess about what it holds is wrong everywhere.
#[test]
fn a_wrong_guess_is_repaired_and_a_failure_can_be_looked_into() {
    let board = Uno::new(World::default());
    let session = PortManager::new(board.clone()).open("COM3", 9600).unwrap();
    let old = image(3000, 1);
    let new: Vec<u8> = old.iter().map(|b| !b).collect();
    upload(&board, &session, &old, None).unwrap();
    let report = upload(&board, &session, &new, Some(&new)).unwrap();
    assert_eq!((report.repaired, report.reconnects), (24, 0));

    let deaf = Uno::new(World {
        start: 60_000,
        ..World::default()
    });
    let session = PortManager::new(deaf).open("COM3", 9600).unwrap();
    let uploader = UnoUploader::new(image(300, 1), None).unwrap();
    assert!(matches!(
        uploader.upload(&session, &mut |_| {}),
        Err(UploadError::NoAnswer)
    ));
    let log = uploader.log();
    assert_eq!(log.matches("The board did not answer.").count(), 3, "{log}");
}

/// Checks the chip itself: `avrdude` waits 250 ms for silence before it first speaks, and is known to work.
/// Speaking every 100 ms, as versions up to 0.6.0 did, overflows the two-byte buffer while the LED flashes.
#[test]
fn the_chip_answers_avrdude_but_not_an_impatient_caller() {
    use bench_ports::Link;
    use std::{thread::sleep, time::Duration};
    let call = |first: u64, every: u64, times: usize| {
        let mut link = Uno::new(World::default());
        link.set_baud(115_200).unwrap();
        link.set_control(false, false).unwrap();
        sleep(Duration::from_millis(100));
        link.set_control(true, true).unwrap();
        sleep(Duration::from_millis(first));
        for _ in 0..times {
            link.write_all(&[0x30, 0x20]).unwrap();
            sleep(Duration::from_millis(every));
        }
        sleep(Duration::from_millis(60));
        link.clear_input().unwrap();
        link.write_all(&[0x75, 0x20]).unwrap();
        sleep(Duration::from_millis(50));
        let mut answer = [0; 64];
        let n = link.read(&mut answer).unwrap();
        answer[..n].to_vec()
    };
    assert_eq!(call(300, 250, 2), [0x14, 0x1E, 0x95, 0x0F, 0x10]);
    assert_eq!(call(50, 100, 4), [0u8; 0]);
}
