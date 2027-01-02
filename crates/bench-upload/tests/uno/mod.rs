//! An ATmega328P that runs the real Optiboot program of the Uno, instruction by instruction and in real time.
//!
//! `optiboot_atmega328.hex` is unchanged from Arduino's AVR package (GPL, version 2 or later). Only what that program
//! uses is here. The serial port behaves as the data sheet says: two bytes wait for the program, a third in the shift
//! register is lost when a fourth begins.

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bench_ports::{Link, NativePort, Opener, PortError};

pub const BOOT: usize = 0x7E00;
const MHZ: u64 = 16;
/// One byte with its start and stop bit at 115200 baud, as the chip's divider makes it.
const BYTE: u64 = 10 * 8 * 17;

const fn ms(n: u64) -> u64 {
    n * 1000 * MHZ
}

/// What differs between boards, computers and sketches.
#[derive(Debug, Clone, Copy)]
pub struct World {
    /// From the reset to the first instruction, in milliseconds. 65 by the Uno's fuses.
    pub start: u64,
    /// How long USB takes, in milliseconds.
    pub out: u64,
    pub back: u64,
    /// The bootloader blinks before it listens. Newer versions, found on clones, do not.
    pub blinks: bool,
    /// The sketch on the board prints without a pause.
    pub chatty: bool,
}

impl Default for World {
    fn default() -> Self {
        World {
            start: 65,
            out: 1,
            back: 2,
            blinks: true,
            chatty: false,
        }
    }
}

pub struct Chip {
    world: World,
    began: Instant,
    now: u64,
    pub flash: Vec<u8>,
    r: [u8; 32],
    ram: Vec<u8>,
    pc: usize,
    sp: usize,
    carry: bool,
    zero: bool,
    /// The sketch runs. What it does is not our matter, except for what it prints.
    sketch: bool,
    asleep_until: u64,
    external: bool,
    watchdog: Option<(u64, u64)>,
    overflow: Option<u64>,
    timer: u8,
    buffer: Vec<u8>,
    busy: u64,
    // Serial
    line: VecDeque<(u64, u8)>,
    free: u64,
    listening: bool,
    fifo: VecDeque<u8>,
    shift: Option<u8>,
    sent: u64,
    host: VecDeque<(u64, u8)>,
    next_print: u64,
    dtr: bool,
    baud: u32,
    pub resets: usize,
    pub lost: usize,
    pub quits: usize,
    pub writes: usize,
}

impl Chip {
    fn new(world: World) -> Self {
        let mut flash = vec![0xFF; 0x8000];
        for line in include_str!("optiboot_atmega328.hex").lines() {
            let bytes: Vec<u8> = (1..line.trim().len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&line[i..i + 2], 16).unwrap())
                .collect();
            if bytes[3] == 0 {
                let at = usize::from(bytes[1]) << 8 | usize::from(bytes[2]);
                flash[at..at + usize::from(bytes[0])].copy_from_slice(&bytes[4..4 + usize::from(bytes[0])]);
            }
        }
        if !world.blinks {
            flash[0x7E42..0x7E44].fill(0); // the waiting jump becomes a `nop`
        }
        Chip {
            world,
            began: Instant::now(),
            now: 0,
            flash,
            r: [0; 32],
            ram: vec![0; 0x900],
            pc: 0,
            sp: 0x8FF,
            carry: false,
            zero: false,
            sketch: true,
            asleep_until: 0,
            external: false,
            watchdog: None,
            overflow: None,
            timer: 0,
            buffer: vec![0xFF; 128],
            busy: 0,
            line: VecDeque::new(),
            free: 0,
            listening: false,
            fifo: VecDeque::new(),
            shift: None,
            sent: 0,
            host: VecDeque::new(),
            next_print: 0,
            dtr: true,
            baud: 9600,
            resets: 0,
            lost: 0,
            quits: 0,
            writes: 0,
        }
    }

    fn reset(&mut self, external: bool) {
        self.external = external;
        self.sketch = false;
        self.listening = false;
        self.fifo.clear();
        self.shift = None;
        self.watchdog = None;
        self.overflow = None;
        self.pc = BOOT;
        self.sp = 0x8FF;
        self.asleep_until = self.now + ms(self.world.start);
    }

    /// Lets the chip live until the present.
    fn live(&mut self) {
        let target = self.began.elapsed().as_micros() as u64 * MHZ;
        while self.now < target {
            if self.sketch {
                self.print(target);
                self.now = target;
                break;
            }
            if self.now < self.asleep_until {
                self.now = self.asleep_until.min(target);
                self.hear();
                continue;
            }
            self.hear();
            if self.watchdog.is_some_and(|(end, _)| self.now >= end) {
                self.quits += 1;
                self.reset(false);
                continue;
            }
            // A loop that waits is skipped to the next thing that can happen.
            if [0x7E42, 0x7F9E, 0x7FAC, 0x7EFE, 0x7F3C, 0x7FD4].contains(&self.pc) {
                let next = [
                    self.watchdog.map(|(end, _)| end),
                    self.overflow.filter(|t| *t > self.now),
                    Some(self.busy).filter(|t| *t > self.now),
                    Some(self.sent).filter(|t| *t > self.now),
                    self.line.front().map(|(t, _)| t + BYTE),
                ];
                let next = next.into_iter().flatten().min().unwrap_or(target);
                self.now = self.now.max(next.min(target).saturating_sub(4));
            }
            self.step();
        }
        // While the sketch runs, nobody reads the line.
        if self.sketch {
            self.line.retain(|(at, _)| at + BYTE > target);
        }
    }

    /// At another speed, what the sketch prints arrives as noise. It holds every byte sooner or later.
    fn print(&mut self, until: u64) {
        while self.world.chatty && self.next_print < until {
            self.next_print = self.next_print.max(self.now) + ms(1);
            let noise = (self.next_print / 77) as u8;
            let byte = if noise.is_multiple_of(5) {
                0x14
            } else if noise % 5 == 1 {
                0x10
            } else {
                noise
            };
            self.host.push_back((self.next_print + ms(self.world.back), byte));
        }
    }

    fn hear(&mut self) {
        while let Some(&(begins, byte)) = self.line.front() {
            if begins + BYTE > self.now {
                break;
            }
            self.line.pop_front();
            if !self.listening {
                continue;
            }
            if self.shift.take().is_some() {
                self.lost += 1;
            }
            if self.fifo.len() < 2 {
                self.fifo.push_back(byte);
            } else {
                self.shift = Some(byte);
            }
        }
    }

    fn read(&mut self, at: usize) -> u8 {
        match at {
            0xC0 => u8::from(!self.fifo.is_empty()) << 7 | u8::from(self.now + BYTE >= self.sent) << 5 | 2,
            0xC6 => {
                let byte = self.fifo.pop_front().unwrap_or(0);
                self.fifo.extend(self.shift.take());
                byte
            }
            0x54 => u8::from(self.external) << 1,
            0x36 => u8::from(self.overflow.is_some_and(|t| self.now >= t)),
            0x57 => u8::from(self.now < self.busy),
            0x23 | 0x24 => 0,
            0x100.. => self.ram[at],
            _ => panic!("read of {at:#x} at {:#x}", self.pc),
        }
    }

    fn write(&mut self, at: usize, value: u8) {
        match at {
            0xC6 => {
                self.sent = self.sent.max(self.now) + BYTE;
                self.host.push_back((self.sent + ms(self.world.back), value));
            }
            0xC1 => self.listening = value & 0x10 != 0,
            0x85 => self.timer = value,
            0x84 => {
                let count = u64::from(self.timer) << 8 | u64::from(value);
                self.overflow = Some(self.now + (0x1_0000 - count) * 1024);
            }
            0x60 if value & 0x10 == 0 => {
                let period = match value {
                    0 => None,
                    0x0E => Some(ms(1000)),
                    0x08 => Some(ms(16)),
                    _ => panic!("watchdog {value:#x}"),
                };
                self.watchdog = period.map(|p| (self.now + p, p));
            }
            0x57 => self.timer = value, // kept for the `spm` that follows
            0x36 | 0x54 | 0x60 | 0x80 | 0x81 | 0xC0 | 0xC2 | 0xC4 | 0x23 | 0x24 => {}
            0x100.. => self.ram[at] = value,
            _ => panic!("write of {at:#x} at {:#x}", self.pc),
        }
    }

    fn pair(&self, n: usize) -> usize {
        usize::from(self.r[n + 1]) << 8 | usize::from(self.r[n])
    }
    fn set_pair(&mut self, n: usize, value: usize) {
        self.r[n] = value as u8;
        self.r[n + 1] = (value >> 8) as u8;
    }

    fn store_program(&mut self) {
        let z = self.pair(30);
        let page = z & !127;
        match self.timer {
            1 => {
                self.buffer[z & 126] = self.r[0];
                self.buffer[(z & 126) + 1] = self.r[1];
            }
            3 => {
                assert!(page < BOOT, "the bootloader must never be erased");
                self.flash[page..page + 128].fill(0xFF);
                self.busy = self.now + ms(4);
            }
            5 => {
                for i in 0..128 {
                    self.flash[page + i] &= self.buffer[i];
                }
                self.buffer.fill(0xFF);
                self.writes += 1;
                self.busy = self.now + ms(4);
            }
            0x11 => {}
            other => panic!("spm {other:#x}"),
        }
        // Above 0x7000 the processor stands still meanwhile.
        if page >= 0x7000 && self.now < self.busy {
            self.now = self.busy;
        }
    }

    fn subtract(&mut self, a: u8, b: u8, carry: bool, chained: bool) -> u8 {
        let all = i16::from(a) - i16::from(b) - i16::from(carry);
        self.carry = all < 0;
        self.zero = all as u8 == 0 && (!chained || self.zero);
        all as u8
    }

    fn step(&mut self) {
        let word = |at: usize| usize::from(self.flash[at + 1]) << 8 | usize::from(self.flash[at]);
        let op = word(self.pc);
        let operand = word((self.pc + 2).min(0x7FFE));
        let long = |op: usize| op & 0xFC0F == 0x9000;
        let skip = if long(operand) { 4 } else { 2 };
        let (d, s) = (op >> 4 & 31, op & 15 | op >> 5 & 16);
        let (high, k) = (16 + (op >> 4 & 15), (op & 15 | op >> 4 & 0xF0) as u8);
        let io = 0x20 + (op & 15 | op >> 5 & 0x30);
        let (bit_io, bit) = (0x20 + (op >> 3 & 31), op & 7);
        let mut next = self.pc + 2;
        let mut cycles = 1;
        match op {
            0x95A8 => {
                if let Some((end, period)) = &mut self.watchdog {
                    *end = self.now + *period;
                }
            }
            0x95E8 => self.store_program(),
            0x9508 => {
                next = (usize::from(self.ram[self.sp + 1]) << 8 | usize::from(self.ram[self.sp + 2])) * 2;
                self.sp += 2;
                cycles = 4;
            }
            0x9409 => {
                // The only `ijmp` starts the sketch.
                self.sketch = true;
                self.watchdog = None;
                self.next_print = self.now;
                return;
            }
            0x9408 => self.carry = true,
            0 => {}
            _ => match op >> 12 {
                0 if op >> 8 == 1 => {
                    let pair = self.pair((op & 15) * 2);
                    self.set_pair((op >> 4 & 15) * 2, pair);
                }
                0 | 1 => {
                    let (a, b) = (self.r[d], self.r[s]);
                    match op >> 10 {
                        1 => _ = self.subtract(a, b, self.carry, true),
                        5 => _ = self.subtract(a, b, false, false),
                        3 | 7 => {
                            let sum = u16::from(a) + u16::from(b) + u16::from(op >> 10 == 7 && self.carry);
                            (self.carry, self.zero) = (sum > 255, sum as u8 == 0);
                            self.r[d] = sum as u8;
                        }
                        other => panic!("{other} at {:#x}", self.pc),
                    }
                }
                2 => {
                    let (a, b) = (self.r[d], self.r[s]);
                    self.r[d] = match op >> 10 & 3 {
                        0 => a & b,
                        1 => a ^ b,
                        2 => a | b,
                        _ => b,
                    };
                    if op >> 10 & 3 != 3 {
                        self.zero = self.r[d] == 0;
                    }
                }
                3 => _ = self.subtract(self.r[high], k, false, false),
                4 => self.r[high] = self.subtract(self.r[high], k, self.carry, true),
                5 => self.r[high] = self.subtract(self.r[high], k, false, false),
                8 | 9 if op & 0xFC00 == 0x9000 => match (op >> 9 & 1, op & 15) {
                    (0, 0) => {
                        self.r[d] = self.read(operand);
                        (next, cycles) = (next + 2, 2);
                    }
                    (1, 0) => {
                        self.write(operand, self.r[d]);
                        (next, cycles) = (next + 2, 2);
                    }
                    (0, n @ (4 | 5)) => {
                        let z = self.pair(30);
                        self.r[d] = self.flash[z];
                        self.set_pair(30, z + (n & 1));
                        cycles = 3;
                    }
                    (0, 12) => self.r[d] = self.read(self.pair(26)),
                    (1, 9) => {
                        let y = self.pair(28);
                        self.write(y, self.r[d]);
                        self.set_pair(28, y + 1);
                        cycles = 2;
                    }
                    (1, 15) => {
                        self.ram[self.sp] = self.r[d];
                        self.sp -= 1;
                        cycles = 2;
                    }
                    (0, 15) => {
                        self.sp += 1;
                        self.r[d] = self.ram[self.sp];
                        cycles = 2;
                    }
                    other => panic!("{other:?} at {:#x}", self.pc),
                },
                8 => {
                    assert_eq!(op & 0xFE0F, 0x8200, "only `st Z`");
                    self.write(self.pair(30), self.r[d]);
                    cycles = 2;
                }
                9 => match op >> 8 & 15 {
                    4 | 5 if op & 15 == 3 => {
                        self.r[d] = self.r[d].wrapping_add(1);
                        self.zero = self.r[d] == 0;
                    }
                    4 | 5 if op & 15 == 10 => {
                        self.r[d] = self.r[d].wrapping_sub(1);
                        self.zero = self.r[d] == 0;
                    }
                    6 | 7 => {
                        let n = 24 + (op >> 4 & 3) * 2;
                        let by = op & 15 | op >> 2 & 0x30;
                        let value = if op >> 8 & 1 == 0 {
                            self.pair(n) + by
                        } else {
                            self.pair(n).wrapping_sub(by)
                        };
                        self.set_pair(n, value & 0xFFFF);
                        cycles = 2;
                    }
                    9 | 11 => {
                        let set = self.read(bit_io) >> bit & 1 == 1;
                        if set == (op >> 8 & 15 == 11) {
                            next += skip;
                        }
                    }
                    10 => cycles = 2, // the LED
                    other => panic!("{other} at {:#x}", self.pc),
                },
                11 if op & 0x800 == 0 => self.r[d] = self.read(io),
                11 => self.write(io, self.r[d]),
                12 | 13 => {
                    if op >> 12 == 13 {
                        let back = next / 2;
                        self.ram[self.sp] = back as u8;
                        self.ram[self.sp - 1] = (back >> 8) as u8;
                        self.sp -= 2;
                    }
                    let by = ((op & 0xFFF) << 4) as i16 >> 4;
                    next = next.wrapping_add_signed(isize::from(by) * 2);
                    cycles = 2;
                }
                14 => self.r[high] = k,
                15 if op & 0x800 == 0 => {
                    let flag = [self.carry, self.zero].get(bit).copied().expect("a known flag");
                    if flag == (op & 0x400 == 0) {
                        let by = ((op >> 3 & 127) << 9) as i16 >> 9;
                        next = next.wrapping_add_signed(isize::from(by) * 2);
                        cycles = 2;
                    }
                }
                15 => {
                    let set = self.r[d] >> bit & 1 == 1;
                    if set == (op & 0x200 != 0) {
                        next += skip;
                    }
                }
                other => panic!("{other} at {:#x}", self.pc),
            },
        }
        self.pc = next;
        self.now += cycles;
    }
}

/// The cable to the chip.
#[derive(Clone)]
pub struct Uno(Arc<Mutex<Chip>>);

impl Uno {
    pub fn new(world: World) -> Self {
        Uno(Arc::new(Mutex::new(Chip::new(world))))
    }
    pub fn with<T>(&self, f: impl FnOnce(&mut Chip) -> T) -> T {
        let mut chip = self.0.lock().unwrap();
        chip.live();
        f(&mut chip)
    }
}

impl Opener for Uno {
    fn open(&self, _: &str, baud: u32) -> Result<Box<dyn Link>, PortError> {
        self.with(|c| c.baud = baud);
        Ok(Box::new(self.clone()))
    }
}

impl Link for Uno {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let end = Instant::now() + Duration::from_millis(10);
        loop {
            let n = self.with(|c| {
                let mut n = 0;
                while n < buffer.len() && c.host.front().is_some_and(|(t, _)| *t <= c.now) {
                    buffer[n] = c.host.pop_front().unwrap().1;
                    n += 1;
                }
                n
            });
            if n > 0 || Instant::now() >= end {
                return Ok(n);
            }
            std::thread::sleep(Duration::from_micros(300));
        }
    }
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.with(|c| {
            assert_eq!(c.baud, 115_200, "the bootloader knows only this speed");
            for byte in bytes {
                let begins = c.free.max(c.now + ms(c.world.out));
                c.free = begins + BYTE;
                c.line.push_back((begins, *byte));
            }
        });
        Ok(())
    }
    fn baud(&self) -> u32 {
        self.with(|c| c.baud)
    }
    fn set_baud(&mut self, baud: u32) -> io::Result<()> {
        self.with(|c| c.baud = baud);
        Ok(())
    }
    fn set_control(&mut self, dtr: bool, _: bool) -> io::Result<()> {
        self.with(|c| {
            if dtr && !c.dtr {
                c.resets += 1;
                c.reset(true);
            }
            c.dtr = dtr;
        });
        Ok(())
    }
    fn clear_input(&mut self) -> io::Result<()> {
        self.with(|c| {
            let now = c.now;
            c.host.retain(|(t, _)| *t > now);
        });
        Ok(())
    }
    fn into_native(self: Box<Self>) -> Option<NativePort> {
        None
    }
}
