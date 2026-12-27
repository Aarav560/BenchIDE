use std::collections::BTreeMap;
use std::path::Path;

use addr2line::{Loader, gimli};
use object::{Object, ObjectSection, ObjectSymbol, SectionFlags, SectionKind, SymbolKind};
use serde::Serialize;

use crate::{ElfError, readable, unreadable};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Symbol {
    pub name: String,
    /// The library it comes from, or `Sketch`, `Core` or `Compiler`.
    pub from: String,
    pub flash: u64,
    pub ram: u64,
}

/// Every function and variable with its size, largest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Memory {
    pub symbols: Vec<Symbol>,
    /// Flash and RAM of each source, largest first.
    pub sources: Vec<(String, u64, u64)>,
}

/// What an address needs: flash, RAM or both.
fn place(section: &object::Section, avr: bool) -> Option<(bool, bool)> {
    let SectionFlags::Elf { sh_flags, .. } = section.flags() else {
        return None;
    };
    if (sh_flags & object::elf::SHF_ALLOC).0 == 0 {
        return None;
    }
    Some(match section.kind() {
        SectionKind::UninitializedData => (false, true),
        SectionKind::Data => (true, true), // its start values sit in flash and are copied
        // Constants of an AVR are copied to RAM as well, but only as part of its data section, which is kind Data.
        SectionKind::Text | SectionKind::ReadOnlyData | SectionKind::ReadOnlyString => {
            // Code that an ESP32 runs from RAM is loaded from flash.
            let name = section.name().unwrap_or_default();
            (
                true,
                !avr && (name.contains("iram") || name.contains("dram") || name.contains("rtc")),
            )
        }
        _ if section.name().is_ok_and(|n| n.contains("bss") || n.contains("noinit")) => (false, true),
        _ => (true, false),
    })
}

/// Names the origin of a source file by its folder.
fn source(file: &str, sketch: &str) -> String {
    let file = file.replace('\\', "/");
    if let Some((_, rest)) = file.rsplit_once("/libraries/") {
        return rest.split('/').next().unwrap_or(rest).into();
    }
    if file.contains("/cores/") || file.contains("/variants/") {
        return "Core".into();
    }
    if file.contains(".ino") || (!sketch.is_empty() && file.contains(sketch)) || file.contains("/sketch/") {
        return "Sketch".into();
    }
    if file.contains("/components/") {
        return "ESP-IDF".into();
    }
    "Compiler".into()
}

/// The source file that declares each variable, by address.
fn variables(file: &object::File) -> Result<BTreeMap<u64, String>, gimli::Error> {
    use gimli::{AttributeValue, DwAt, Operation};
    type Bytes<'a> = gimli::EndianSlice<'a, gimli::LittleEndian>;
    let sections = gimli::DwarfSections::load(|id| -> Result<_, gimli::Error> {
        let data = file.section_by_name(id.name()).and_then(|s| s.uncompressed_data().ok());
        Ok(data.unwrap_or_default())
    })?;
    let dwarf = sections.borrow(|s| Bytes::new(s, gimli::LittleEndian));
    let mut found = BTreeMap::new();
    let mut units = dwarf.units();
    while let Some(header) = units.next()? {
        let unit = dwarf.unit(header)?;
        let mut entries = unit.entries();
        while let Some(entry) = entries.next_dfs()? {
            if entry.tag() != gimli::DW_TAG_variable {
                continue;
            }
            let Some(AttributeValue::Exprloc(at)) = entry.attr_value(gimli::DW_AT_location) else {
                continue;
            };
            let Ok(Some(Operation::Address { address })) = at.operations(unit.encoding()).next() else {
                continue;
            };
            // A static member or an `extern` is declared in one place and defined in another.
            let number = |name: DwAt| -> Result<Option<u64>, gimli::Error> {
                let number = |v: AttributeValue<_>| match v {
                    AttributeValue::FileIndex(n) => Some(n),
                    v => v.udata_value(),
                };
                if let Some(n) = entry.attr_value(name).and_then(number) {
                    return Ok(Some(n));
                }
                for link in [gimli::DW_AT_specification, gimli::DW_AT_abstract_origin] {
                    if let Some(AttributeValue::UnitRef(at)) = entry.attr_value(link) {
                        return Ok(unit.entry(at)?.attr_value(name).and_then(number));
                    }
                }
                Ok(None)
            };
            let (Some(index), Some(program)) = (number(gimli::DW_AT_decl_file)?, &unit.line_program) else {
                continue;
            };
            if let Some(file) = program.header().file(index) {
                let mut path = match file.directory(program.header()) {
                    Some(folder) => dwarf.attr_string(&unit, folder)?.to_string_lossy().into_owned(),
                    None => String::new(),
                };
                path.push('/');
                path.push_str(&dwarf.attr_string(&unit, file.path_name())?.to_string_lossy());
                found.insert(address, path);
            }
        }
    }
    Ok(found)
}

/// The bytes of a function by where they were written. The compiler merges small functions into their callers.
fn origins(loader: Option<&Loader>, low: u64, size: u64, sketch: &str) -> BTreeMap<String, u64> {
    let mut parts = BTreeMap::new();
    if let Some(Ok(lines)) = loader.map(|l| l.find_location_range(low, low + size)) {
        for (start, length, location) in lines {
            let end = (start + length).min(low + size);
            if let Some(file) = location.file {
                *parts.entry(source(file, sketch)).or_default() += end.saturating_sub(start.max(low));
            }
        }
    }
    let known: u64 = parts.values().sum();
    if known < size {
        *parts.entry("Compiler".into()).or_default() += size - known;
    }
    parts
}

/// Reads the sizes. `sketch` is the sketch's folder.
pub fn memory(elf: &Path, sketch: &Path) -> Result<Memory, ElfError> {
    let bytes = std::fs::read(elf).map_err(unreadable)?;
    let file = object::File::parse(&*bytes).map_err(unreadable)?;
    let loader = Loader::new(elf).ok();
    let sketch = sketch.to_string_lossy().replace('\\', "/");
    let avr = file.architecture() == object::Architecture::Avr;
    // Without this information the sizes are still right; only their owners are missing.
    let variables = variables(&file).unwrap_or_default();
    let mut sources = BTreeMap::<String, (u64, u64)>::new();
    // One address can have several names; the first one counts.
    let mut seen = BTreeMap::new();
    for symbol in file.symbols() {
        if symbol.size() == 0 || !matches!(symbol.kind(), SymbolKind::Text | SymbolKind::Data | SymbolKind::Unknown) {
            continue;
        }
        let Some(section) = symbol.section_index().and_then(|i| file.section_by_index(i).ok()) else {
            continue;
        };
        let Some((flash, ram)) = place(&section, avr) else {
            continue;
        };
        seen.entry(symbol.address()).or_insert_with(|| {
            let name = readable(symbol.name().unwrap_or("?"));
            let parts = match variables.get(&symbol.address()) {
                Some(file) => BTreeMap::from([(source(file, &sketch), symbol.size())]),
                None if symbol.kind() == SymbolKind::Text => {
                    origins(loader.as_ref(), symbol.address(), symbol.size(), &sketch)
                }
                None => BTreeMap::from([("Compiler".to_string(), symbol.size())]),
            };
            let from = parts
                .iter()
                .max_by_key(|p| p.1)
                .map(|p| p.0.clone())
                .unwrap_or_default();
            for (part, bytes) in parts {
                let sum = sources.entry(part).or_default();
                *sum = (sum.0 + bytes * u64::from(flash), sum.1 + bytes * u64::from(ram));
            }
            let size = |on: bool| if on { symbol.size() } else { 0 };
            Symbol {
                name,
                from,
                flash: size(flash),
                ram: size(ram),
            }
        });
    }
    let mut symbols: Vec<Symbol> = seen.into_values().collect();
    symbols.sort_by_key(|s| std::cmp::Reverse(s.flash + s.ram));
    let mut sources: Vec<_> = sources
        .into_iter()
        .map(|(name, (flash, ram))| (name, flash, ram))
        .collect();
    sources.sort_by_key(|s| std::cmp::Reverse(s.1 + s.2));
    symbols.truncate(400);
    Ok(Memory { symbols, sources })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_are_named_by_folder() {
        for (file, name) in [
            ("C:\\Users\\a\\Arduino\\libraries\\Servo\\src\\avr\\Servo.cpp", "Servo"),
            ("/x/packages/arduino/hardware/avr/1.8.8/cores/arduino/Print.cpp", "Core"),
            ("/x/radar/radar.ino", "Sketch"),
            ("/x/radar/motor.h", "Sketch"),
            ("../../../libgcc/config/avr/lib1funcs.S", "Compiler"),
        ] {
            assert_eq!(source(file, "/x/radar"), name, "{file}");
        }
    }
}
