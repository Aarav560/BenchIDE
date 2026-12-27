use bench_stream::{Detection, Format, Parser, detect, serial_baud};

fn pairs(readings: &[bench_stream::Reading]) -> Vec<Vec<(String, f64)>> {
    readings
        .iter()
        .map(|r| r.fields.iter().map(|f| (f.name.clone(), f.value)).collect())
        .collect()
}
fn radar(parser: &mut Parser, text: &str) -> Vec<(f64, f64)> {
    parser
        .push(text.as_bytes())
        .iter()
        .map(|r| (r.get("angle").unwrap(), r.get("distance").unwrap()))
        .collect()
}
fn sweep(step: impl Fn(i32) -> String) -> Vec<u8> {
    (15..=165)
        .chain((15..165).rev())
        .map(step)
        .collect::<String>()
        .into_bytes()
}

#[test]
fn radar_needs_no_newline() {
    let mut p = Parser::new(Format::Radar);
    assert_eq!(radar(&mut p, "15,38.16,37.17,"), [(15.0, 38.0), (16.0, 37.0)]);
    assert_eq!(radar(&mut p, "36."), [(17.0, 36.0)]);
    assert_eq!(p.bad(), 0);
}

#[test]
fn radar_accepts_newlines_between_readings() {
    let mut p = Parser::new(Format::Radar);
    assert_eq!(radar(&mut p, "15,38.\r\n16,37.\r\n"), [(15.0, 38.0), (16.0, 37.0)]);
    assert_eq!(p.bad(), 0);
}

#[test]
fn radar_with_decimals_uses_the_second_stop() {
    let mut p = Parser::new(Format::RadarDecimal);
    assert_eq!(radar(&mut p, "90,12.50.91,13.00."), [(90.0, 12.5), (91.0, 13.0)]);
}

#[test]
fn a_damaged_reading_is_counted_and_the_next_one_survives() {
    let mut p = Parser::new(Format::Radar);
    assert_eq!(
        radar(&mut p, "15,38.16\u{fffd}37.17,36.9999,3.18,5."),
        [(15.0, 38.0), (17.0, 36.0), (18.0, 5.0)]
    );
    assert_eq!(p.bad(), 2);
}

#[test]
fn joining_mid_stream_drops_the_reading_that_may_be_cut() {
    // "5,38." is really the end of "115,38."; showing an echo at 5 degrees would be a lie.
    let mut p = Parser::joining(Format::Radar);
    assert_eq!(radar(&mut p, "5,38.116,40."), [(116.0, 40.0)]);
    assert_eq!(p.bad(), 0);
}

#[test]
fn csv_takes_names_from_a_header() {
    let mut p = Parser::new(Format::Csv);
    let got = p.push(b"temp,hum\n21.5,40\nnan,3\n1,2,3\n");
    assert_eq!(
        pairs(&got),
        vec![
            vec![("temp".into(), 21.5), ("hum".into(), 40.0)],
            vec![("value1".into(), 1.0), ("value2".into(), 2.0), ("value3".into(), 3.0)],
        ]
    );
    assert_eq!(p.bad(), 1);
}

#[test]
fn labels_in_the_styles_people_write() {
    for text in [
        "temp:21.5,hum:40\n",
        "temp:21.5 hum:40\n",
        "temp: 21.5, hum: 40\r\n",
        "temp=21.5\thum=40\n",
    ] {
        let mut p = Parser::new(Format::Labels);
        let got = p.push(text.as_bytes());
        assert_eq!(
            pairs(&got),
            vec![vec![("temp".into(), 21.5), ("hum".into(), 40.0)]],
            "{text:?}"
        );
    }
}

#[test]
fn json_lines_flatten_and_ignore_text() {
    let mut p = Parser::new(Format::JsonLines);
    let got = p.push(
        br#"{"imu":{"x":1.5},"ok":true,"name":"a"}
{"broken":
"#,
    );
    assert_eq!(pairs(&got), vec![vec![("imu.x".into(), 1.5), ("ok".into(), 1.0)]]);
    assert_eq!(p.bad(), 1);
}

#[test]
fn a_stream_without_terminator_stays_small_and_recovers() {
    let mut p = Parser::new(Format::Csv);
    assert!(p.push(&vec![b'7'; 1_000_000]).is_empty());
    assert_eq!(p.push(b"\n1,2\n").len(), 1);
    assert_eq!(p.bad(), 1);
}

#[test]
fn detects_each_format() {
    let whole = sweep(|a| format!("{a},{}.", 20 + a % 7));
    let lines = sweep(|a| format!("{a},{}.\r\n", 20 + a % 7));
    let decimal = sweep(|a| format!("{a},{:.2}.", 20.0 + f64::from(a % 7) / 3.0));
    let csv = sweep(|a| format!("{}.5,{}\n", a, a * 2));
    let csv_floats = sweep(|a| format!("{:.2},{:.2}\n", f64::from(a) / 7.0, 3.0));
    let labels = sweep(|a| format!("t:{a} h:4.5\n"));
    let json = sweep(|a| format!("{{\"t\":{a}}}\n"));
    for (data, format) in [
        (&whole, Format::Radar),
        (&lines, Format::Radar),
        (&decimal, Format::RadarDecimal),
        (&csv, Format::Csv),
        (&csv_floats, Format::Csv),
        (&labels, Format::Labels),
        (&json, Format::JsonLines),
    ] {
        // Whatever moment we join at, the answer must be the same.
        for start in 0..40 {
            assert_eq!(
                detect(&data[start..start + 400]),
                Detection::Found(format),
                "{format:?} from byte {start}"
            );
        }
    }
}

#[test]
fn single_column_numbers_are_csv() {
    let data = sweep(|a| format!("{}\n", a * 3));
    assert_eq!(detect(&data[1..300]), Detection::Found(Format::Csv));
}

#[test]
fn ambiguous_decimals_are_not_guessed() {
    // Decimal angle and whole distance: "12.90.25," fits both readings of the format.
    let data = sweep(|a| format!("{:.2},{}.", 90.0 + f64::from(a * 37 % 100) / 100.0, 10 + a % 80));
    assert!(matches!(detect(&data), Detection::Unclear(_)));
}

#[test]
fn text_is_not_data() {
    assert_eq!(
        detect(b"Hello, world.\nReady.\nWaiting, please.\nStill here.\nBye.\nx\n"),
        Detection::Unknown
    );
    assert_eq!(detect(b""), Detection::Unknown);
    assert_eq!(detect(b"15,38.16,3"), Detection::Unknown);
}

/// A tiny xorshift generator: repeatable, and no dependency for one test.
struct Noise(u64);
impl Noise {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn noise_never_panics_and_chunking_never_matters() {
    let mut noise = Noise(0x5eed);
    let alphabet = b"0123456789,.:;=\t\r\n {}\"-einfa\xff\x00\xc3";
    for round in 0..3000 {
        let data: Vec<u8> = (0..200)
            .map(|_| {
                let r = noise.next();
                if round % 2 == 0 {
                    r as u8
                } else {
                    alphabet[(r % alphabet.len() as u64) as usize]
                }
            })
            .collect();
        detect(&data);
        for format in Format::ALL {
            let mut whole = Parser::new(format);
            let expected = whole.push(&data);
            let mut pieces = Parser::new(format);
            let mut got = Vec::new();
            let mut rest = &data[..];
            while !rest.is_empty() {
                let (now, later) = rest.split_at((noise.next() as usize % 9 + 1).min(rest.len()));
                got.extend(pieces.push(now));
                rest = later;
            }
            assert_eq!(got, expected);
            assert_eq!(pieces.bad(), whole.bad());
            assert!(got.iter().flat_map(|r| &r.fields).all(|f| f.value.is_finite()));
        }
    }
}

#[test]
fn finds_the_baud_rate() {
    let bauds = |s| serial_baud(s);
    assert_eq!(bauds("void setup(){ Serial.begin(9600); }")["Serial"], 9600);
    assert_eq!(
        bauds("#define BAUD 115200\nvoid setup(){ Serial . x; Serial.begin(BAUD, SERIAL_8N1); }")["Serial"],
        115200
    );
    assert_eq!(
        bauds("const long speed = 57600; // fast\nvoid setup(){ Serial1.begin( speed ); }")["Serial1"],
        57600
    );
    assert_eq!(
        bauds("// Serial.begin(300);\n/* Serial.begin(1200); */ Serial.begin(115200UL);")["Serial"],
        115200
    );
    assert_eq!(bauds("char*u=\"http://x\"; Serial.begin(4800);")["Serial"], 4800);
    assert!(bauds("Serial.begin(F_CPU / 16); lcd.begin(16, 2);").is_empty());
}

/// The pin helper prints lines of its own between the sketch's data.
#[test]
fn lines_of_the_pin_helper_are_not_data() {
    let mut radar = Parser::new(Format::Radar);
    let found = radar.push(b"14,20.\n~pins 10=1 A0=512 \r\n15,21.16,22.");
    assert_eq!(found.len(), 3);
    assert_eq!(found[1].fields[0].value, 15.0);
    assert_eq!(radar.bad(), 0);
    let mut text = String::new();
    for i in 0..20 {
        text += &format!("temp:{i}\r\n\n~pins 2=1 \r\n");
    }
    assert_eq!(detect(text.as_bytes()), Detection::Found(Format::Labels));
}
