// SPDX-License-Identifier: GPL-3.0-only
//! Mitschnitt eines Terminals als lesbare Textdatei: ohne Farb- und Steuercodes,
//! jede Zeile mit Uhrzeit.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use chrono::Local;

/// Höchste Zeilenbreite im Mitschnitt. Längere Zeilen werden umbrochen, Cursor-Sprünge
/// begrenzt. Ohne Grenze reicht eine Ausgabe wie `ESC[99999999999C` und ein Zeichen,
/// um Milliarden Leerzeichen anzulegen und die App mit vollem Speicher abstürzen zu lassen.
const MAX_COL: usize = 4096;

#[derive(Clone, Copy, PartialEq)]
enum Esc {
    /// Normaler Text
    None,
    /// Nach ESC
    Start,
    /// ESC [ ... bis zum Endzeichen
    Csi,
    /// ESC ] ... bis BEL oder ESC \
    Osc,
    /// Zeichenketten wie DCS (ESC P) bis ESC \
    Str,
    /// Innerhalb von OSC oder Str nach ESC
    StrEsc,
    /// ESC ( X und Verwandte: noch ein Zeichen überspringen
    Skip,
}

pub struct LogWriter {
    out: BufWriter<File>,
    path: PathBuf,
    /// Aktuelle Zeile mit Cursor, damit \r und Rücktaste wie im Terminal wirken
    line: Vec<char>,
    col: usize,
    esc: Esc,
    csi: Vec<u8>,
    utf8: Vec<u8>,
    lines: u64,
}

/// Dateiname aus Servername und Startzeit.
pub fn file_name(label: &str) -> String {
    let clean: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '-' })
        .collect();
    let clean = clean.trim_matches('-');
    let clean = if clean.is_empty() { "server" } else { clean };
    format!("{}_{}.log", clean, Local::now().format("%Y-%m-%d_%H-%M-%S"))
}

impl LogWriter {
    pub fn create(dir: &Path, label: &str, target: &str) -> std::io::Result<Self> {
        fs::create_dir_all(dir)?;
        let mut path = dir.join(file_name(label));
        // Zwei Mitschnitte in derselben Sekunde
        let mut n = 2;
        while path.exists() {
            path = dir.join(file_name(&format!("{label}-{n}")));
            n += 1;
        }
        let mut out = BufWriter::new(File::create(&path)?);
        writeln!(out, "# Munz SSH Mitschnitt")?;
        writeln!(out, "# Server: {label} ({target})")?;
        writeln!(out, "# Start: {}", Local::now().format("%d.%m.%Y %H:%M:%S"))?;
        writeln!(out)?;
        out.flush()?;
        Ok(Self { out, path, line: Vec::new(), col: 0, esc: Esc::None, csi: Vec::new(), utf8: Vec::new(), lines: 0 })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn put(&mut self, c: char) {
        if self.col >= MAX_COL {
            // Überlange Zeile: wie ein Terminal umbrechen statt endlos zu puffern
            self.newline();
        }
        if self.col < self.line.len() {
            self.line[self.col] = c;
        } else {
            while self.line.len() < self.col {
                self.line.push(' ');
            }
            self.line.push(c);
        }
        self.col += 1;
    }

    fn newline(&mut self) {
        let text: String = self.line.iter().collect();
        let _ = writeln!(self.out, "[{}] {}", Local::now().format("%H:%M:%S"), text.trim_end());
        self.line.clear();
        self.col = 0;
        self.lines += 1;
    }

    fn csi_end(&mut self, fin: u8) {
        let n = std::str::from_utf8(&self.csi)
            .ok()
            .and_then(|p| p.trim_start_matches('?').split(';').next().and_then(|x| x.parse::<usize>().ok()))
            .unwrap_or(0);
        match fin {
            // Zeile ab Cursor löschen (0), bis Cursor (1), ganz (2)
            b'K' => match n {
                1 => {
                    for i in 0..self.col.min(self.line.len()) {
                        self.line[i] = ' ';
                    }
                }
                2 => {
                    self.line.clear();
                }
                _ => self.line.truncate(self.col),
            },
            b'D' => self.col = self.col.saturating_sub(n.max(1)),
            b'C' => self.col = self.col.saturating_add(n.max(1)).min(MAX_COL - 1),
            b'G' => self.col = (n.max(1) - 1).min(MAX_COL - 1),
            b'P' => {
                // Zeichen löschen
                let end = (self.col + n.max(1)).min(self.line.len());
                if self.col < end {
                    self.line.drain(self.col..end);
                }
            }
            // Bildschirm löschen: aktuelle Zeile verwerfen
            b'J' if n == 2 || n == 3 => {
                self.line.clear();
                self.col = 0;
            }
            _ => {}
        }
        self.csi.clear();
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            match self.esc {
                Esc::Start => {
                    self.esc = match b {
                        b'[' => Esc::Csi,
                        b']' => Esc::Osc,
                        b'P' | b'_' | b'^' | b'X' => Esc::Str,
                        b'(' | b')' | b'*' | b'+' | b'#' | b'%' => Esc::Skip,
                        _ => Esc::None,
                    };
                    continue;
                }
                Esc::Csi => {
                    if (0x40..=0x7e).contains(&b) {
                        self.esc = Esc::None;
                        self.csi_end(b);
                    } else if self.csi.len() < 32 {
                        self.csi.push(b);
                    }
                    continue;
                }
                Esc::Osc | Esc::Str => {
                    if b == 0x07 {
                        self.esc = Esc::None;
                    } else if b == 0x1b {
                        self.esc = Esc::StrEsc;
                    }
                    continue;
                }
                Esc::StrEsc => {
                    self.esc = if b == b'\\' { Esc::None } else { Esc::Osc };
                    continue;
                }
                Esc::Skip => {
                    self.esc = Esc::None;
                    continue;
                }
                Esc::None => {}
            }
            match b {
                0x1b => {
                    self.utf8.clear();
                    self.esc = Esc::Start;
                }
                b'\n' => self.newline(),
                b'\r' => self.col = 0,
                0x08 => self.col = self.col.saturating_sub(1),
                b'\t' => {
                    let next = (self.col / 8 + 1) * 8;
                    while self.col < next {
                        self.put(' ');
                    }
                }
                0x00..=0x1f | 0x7f => {}
                _ => {
                    self.utf8.push(b);
                    let need = match self.utf8[0] {
                        0x00..=0x7f => 1,
                        0xc0..=0xdf => 2,
                        0xe0..=0xef => 3,
                        0xf0..=0xf7 => 4,
                        _ => {
                            self.utf8.clear();
                            continue;
                        }
                    };
                    if self.utf8.len() >= need {
                        let s = String::from_utf8_lossy(&self.utf8).into_owned();
                        self.utf8.clear();
                        for c in s.chars() {
                            self.put(c);
                        }
                    }
                }
            }
        }
        let _ = self.out.flush();
    }

    /// Angefangene Zeile schreiben und Ende vermerken.
    pub fn finish(&mut self) -> PathBuf {
        if !self.line.is_empty() {
            self.newline();
        }
        let _ = writeln!(self.out);
        let _ = writeln!(self.out, "# Ende: {}", Local::now().format("%d.%m.%Y %H:%M:%S"));
        let _ = self.out.flush();
        self.path.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(dir: &Path, input: &[&[u8]]) -> Vec<String> {
        let mut w = LogWriter::create(dir, "Test Server", "tester@127.0.0.1:22").unwrap();
        for chunk in input {
            w.feed(chunk);
        }
        let p = w.finish();
        let text = fs::read_to_string(p).unwrap();
        text.lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .map(|l| l[11..].to_string())
            .collect()
    }

    #[test]
    fn strips_colors_and_keeps_text() {
        let dir = tempdir();
        let out = body(
            &dir,
            &[b"\x1b[01;32mtester@vm\x1b[00m:\x1b[01;34m~\x1b[00m$ ls\r\n", b"\x1b]0;tester@vm: ~\x07a.txt  b\xc3\xa4r.txt\r\n"],
        );
        assert_eq!(out, vec!["tester@vm:~$ ls", "a.txt  bär.txt"]);
    }

    #[test]
    fn huge_cursor_jump_stays_bounded() {
        let dir = tempdir();
        // Befund F-04: früher Milliarden Leerzeichen im Speicher
        let out = body(&dir, &[b"a\x1b[99999999999Cb\n", b"\x1b[18446744073709551615Gc\n", b"\x1b[99999999999C\x1b[99999999999Cd\n"]);
        assert_eq!(out.len(), 3);
        for l in &out {
            assert!(l.chars().count() <= MAX_COL, "Zeile zu lang: {}", l.len());
        }
        assert!(out[0].starts_with('a') && out[0].ends_with('b'));
        assert!(out[2].ends_with('d'));
    }

    #[test]
    fn endless_line_is_wrapped() {
        let dir = tempdir();
        let long = vec![b'x'; MAX_COL * 3 + 5];
        let out = body(&dir, &[&long, b"\n"]);
        assert_eq!(out.len(), 4);
        assert!(out.iter().all(|l| l.len() <= MAX_COL));
        assert_eq!(out.iter().map(|l| l.len()).sum::<usize>(), MAX_COL * 3 + 5);
    }

    #[test]
    fn carriage_return_and_backspace_overwrite() {
        let dir = tempdir();
        // Fortschrittsanzeige mit \r, Tippfehler mit Rücktaste, Zeile löschen mit ESC[K
        let out = body(&dir, &[b"10%\r50%\r100%\n", b"lss\x08 \x08 -la\n", b"abcdef\r\x1b[Kxyz\n"]);
        assert_eq!(out, vec!["100%", "ls -la", "xyz"]);
    }

    #[test]
    fn split_utf8_and_escape_across_chunks() {
        let dir = tempdir();
        let out = body(&dir, &[b"gr\xc3", b"\xbc\xc3\x9f \x1b[3", b"1mrot\x1b[0m\n"]);
        assert_eq!(out, vec!["grüß rot"]);
    }

    #[test]
    fn file_name_is_safe() {
        let n = file_name("Webserver/Prod: 1");
        assert!(n.starts_with("Webserver-Prod--1_"));
        assert!(n.ends_with(".log"));
    }

    fn tempdir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("munz-log-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&d).unwrap();
        d
    }
}
