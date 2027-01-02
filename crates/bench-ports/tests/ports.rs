use std::io::Cursor;
use std::time::{Duration, Instant};

use bench_ports::{Chunk, Event, PortError, PortManager, Recorder, Recording, SimBoard, SimOpener, Subscription};

const SOON: Duration = Duration::from_secs(2);

fn recording(chunks: &[(u64, &str)]) -> Recording {
    Recording {
        baud: 9600,
        chunks: chunks
            .iter()
            .map(|(ms, s)| Chunk {
                at: Duration::from_millis(*ms),
                bytes: s.as_bytes().to_vec(),
            })
            .collect(),
    }
}
fn setup(board: &SimBoard) -> (PortManager, SimOpener) {
    let opener = SimOpener::default();
    opener.add("COM3", board.clone());
    (PortManager::new(opener.clone()), opener)
}
/// Collects data until `text` was seen, failing if it takes too long.
fn expect(sub: &Subscription, text: &str) {
    let mut seen = Vec::new();
    let end = Instant::now() + SOON;
    while !String::from_utf8_lossy(&seen).contains(text) {
        assert!(Instant::now() < end, "only saw {:?}", String::from_utf8_lossy(&seen));
        if let Some(Event::Data { bytes, .. }) = sub.next(Duration::from_millis(50)) {
            seen.extend_from_slice(&bytes);
        }
    }
}
/// Skips data and returns the next other event.
fn signal(sub: &Subscription) -> Event {
    let end = Instant::now() + SOON;
    loop {
        match sub.next(Duration::from_millis(50)) {
            Some(Event::Data { .. }) | None => assert!(Instant::now() < end, "no signal"),
            Some(event) => return event,
        }
    }
}

#[test]
fn everyone_hears_everything_through_one_handle() {
    let board = SimBoard::new(recording(&[(30, "15,38."), (60, "16,37.")]));
    let (ports, _) = setup(&board);
    let view = ports.open("COM3", 9600).unwrap();
    let panel = ports.open("COM3", 9600).unwrap();
    let (a, b) = (view.subscribe(1000), panel.subscribe(1000));
    expect(&a, "15,38.16,37.");
    expect(&b, "15,38.16,37.");
    assert_eq!(board.times_opened(), 1);
}

#[test]
fn replay_keeps_real_time() {
    let board = SimBoard::new(recording(&[(0, "a"), (200, "b")]));
    let (ports, _) = setup(&board);
    let start = Instant::now();
    let session = ports.open("COM3", 9600).unwrap();
    let sub = session.subscribe(1000);
    expect(&sub, "b");
    assert!(start.elapsed() >= Duration::from_millis(195), "{:?}", start.elapsed());
}

#[test]
fn a_slow_listener_loses_old_data_and_holds_up_nobody() {
    let chunks: Vec<(u64, String)> = (0..100).map(|i| (20 + i, format!("{i:03}|"))).collect();
    let board = SimBoard::new(recording(
        &chunks.iter().map(|(t, s)| (*t, s.as_str())).collect::<Vec<_>>(),
    ));
    let (ports, _) = setup(&board);
    let session = ports.open("COM3", 9600).unwrap();
    let (slow, fast) = (session.subscribe(40), session.subscribe(10_000));
    expect(&fast, "099|");
    let Some(Event::Lost(lost)) = slow.next(SOON) else {
        panic!("loss must be reported first")
    };
    let mut kept = Vec::new();
    while let Some(Event::Data { bytes, .. }) = slow.next(Duration::from_millis(20)) {
        kept.extend_from_slice(&bytes);
    }
    assert_eq!(
        lost + kept.len(),
        400,
        "every byte is either delivered or reported lost"
    );
    assert!(
        kept.len() <= 40 && kept.ends_with(b"098|099|"),
        "the newest data is kept"
    );
}

#[test]
fn writes_reach_the_board() {
    let board = SimBoard::new(recording(&[]));
    let (ports, _) = setup(&board);
    ports.open("COM3", 9600).unwrap().write(b"led on\n").unwrap();
    assert_eq!(board.received(), b"led on\n");
}

#[test]
fn borrowing_pauses_listeners_and_restores_the_baud_rate() {
    let board = SimBoard::new(recording(&[(0, "x")])).repeating();
    let (ports, _) = setup(&board);
    let session = ports.open("COM3", 9600).unwrap();
    let sub = session.subscribe(100_000);
    {
        let mut port = session.borrow().unwrap();
        assert_eq!(signal(&sub), Event::Paused);
        port.link().unwrap().set_baud(115_200).unwrap();
        assert_eq!(
            sub.next(Duration::from_millis(60)),
            None,
            "an upload's bytes are not serial output"
        );
        assert!(matches!(session.write(b"a"), Err(PortError::Borrowed(_))));
        assert!(matches!(session.borrow(), Err(PortError::Borrowed(_))));
    }
    assert_eq!(signal(&sub), Event::Resumed);
    assert_eq!(board.baud(), 9600);
    session.write(b"b").unwrap();
    expect(&sub, "x");
}

#[test]
fn a_panicking_upload_still_returns_the_port() {
    let board = SimBoard::new(recording(&[(0, "x")])).repeating();
    let (ports, _) = setup(&board);
    let session = ports.open("COM3", 9600).unwrap();
    let sub = session.subscribe(1000);
    let borrower = session.clone();
    let crashed = std::thread::spawn(move || {
        let _port = borrower.borrow().unwrap();
        std::panic::resume_unwind(Box::new("uploader bug"));
    });
    assert!(crashed.join().is_err());
    assert_eq!(signal(&sub), Event::Paused);
    assert_eq!(signal(&sub), Event::Resumed);
    expect(&sub, "x");
}

#[test]
fn a_port_that_was_closed_during_an_upload_is_reopened() {
    let board = SimBoard::new(recording(&[(0, "x")])).repeating();
    let (ports, _) = setup(&board);
    let session = ports.open("COM3", 9600).unwrap();
    let sub = session.subscribe(1000);
    let mut port = session.borrow().unwrap();
    drop(port.take());
    assert!(!board.is_open(), "another program can use the port now");
    assert!(port.link().is_err());
    drop(port);
    assert_eq!(signal(&sub), Event::Paused);
    assert_eq!(signal(&sub), Event::Resumed);
    assert_eq!(board.times_opened(), 2);
}

#[test]
fn unplugging_is_reported_once_and_the_port_can_be_opened_again() {
    let board = SimBoard::new(recording(&[(0, "x")])).repeating();
    let (ports, opener) = setup(&board);
    let session = ports.open("COM3", 9600).unwrap();
    let sub = session.subscribe(1000);
    expect(&sub, "x");
    opener.remove("COM3");
    assert!(matches!(signal(&sub), Event::Closed(_)));
    assert_eq!(sub.next(Duration::from_millis(50)), None);
    assert!(!session.is_open());
    assert!(matches!(session.write(b"a"), Err(PortError::Closed(_))));
    assert!(matches!(ports.open("COM3", 9600), Err(PortError::NotFound(_))));
    opener.add("COM3", SimBoard::new(recording(&[(0, "back")])));
    expect(&ports.open("COM3", 9600).unwrap().subscribe(1000), "back");
}

#[test]
fn dropping_the_last_session_frees_the_port() {
    let board = SimBoard::new(recording(&[]));
    let (ports, _) = setup(&board);
    drop(ports.open("COM3", 9600).unwrap());
    let end = Instant::now() + SOON;
    while board.is_open() {
        assert!(Instant::now() < end, "port still held");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn recordings_survive_a_round_trip() {
    let mut original = recording(&[(0, "15,38.\r\n"), (5, "tab\t back\\slash \"q\" 'x'"), (5, "")]);
    original.chunks.push(Chunk {
        at: Duration::from_millis(9),
        bytes: (0..=255).collect(),
    });
    let mut file = Vec::new();
    original.save(&mut file).unwrap();
    assert_eq!(Recording::load(Cursor::new(&file)).unwrap(), original);
}

#[test]
fn a_live_recording_can_be_replayed() {
    let mut file = Vec::new();
    let mut recorder = Recorder::new(&mut file, 115_200).unwrap();
    recorder.add(Instant::now(), b"1,2.").unwrap();
    let loaded = Recording::load(Cursor::new(&file)).unwrap();
    assert_eq!(
        (loaded.baud, loaded.chunks[0].bytes.as_slice()),
        (115_200, &b"1,2."[..])
    );
}

#[test]
fn broken_recordings_say_where() {
    for (text, part) in [
        ("hello", "not a BenchIDE"),
        ("benchrec 1 9600\n5 a\n3 b", "Line 3"),
        ("benchrec 1 9600\n5 \\q", "Line 2"),
    ] {
        let error = Recording::load(Cursor::new(text)).unwrap_err().to_string();
        assert!(error.contains(part), "{error}");
    }
}

#[test]
fn a_port_can_be_opened_again_right_after_it_was_closed() {
    let opener = SimOpener::default();
    opener.add(
        "COM3",
        SimBoard::new(Recording {
            baud: 9600,
            chunks: Vec::new(),
        }),
    );
    let ports = PortManager::new(opener);
    for round in 0..20 {
        let baud = if round % 2 == 0 { 9600 } else { 115_200 };
        let session = ports.open("COM3", baud).unwrap();
        assert_eq!(session.baud(), baud);
    }
}

#[test]
fn the_port_is_free_as_soon_as_an_upload_ends() {
    let board = SimBoard::new(recording(&[]));
    let (ports, _) = setup(&board);
    let session = ports.open("COM3", 9600).unwrap();
    for baud in [115_200, 9600, 57_600].repeat(30) {
        let mut port = session.borrow().unwrap();
        port.link().unwrap().set_baud(1200).unwrap();
        drop(port);
        session.set_baud(baud).unwrap();
        assert_eq!(session.baud(), baud);
    }
}
