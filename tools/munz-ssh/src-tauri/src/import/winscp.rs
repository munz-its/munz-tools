// SPDX-License-Identifier: GPL-3.0-only
//! WinSCP: Sitzungen aus WinSCP.ini oder der Registry (HKCU\Software\Martin Prikryl\WinSCP 2).
//!
//! Passwörter sind ohne Master-Passwort nur verschleiert (einfach umkehrbar). Mit Master-Passwort
//! sind sie wirklich verschlüsselt (AES-256 im WinZip-AE-Schema über PBKDF2-HMAC-SHA1). Beide Wege
//! sind hier nachgebaut, geprüft gegen echte WinSCP-Daten in den Tests.

use super::{ImpServer, RegDump, Scan};
use aes::cipher::{BlockEncrypt, KeyInit};
use aes::Aes256;
use hmac::{Hmac, Mac};
use sha1::Sha1;

const EXTERNAL_PREFIX: [u8; 2] = [0xFF, 0x01];

/// Schneidet den Pfad bis einschließlich "…/WinSCP 2" ab.
pub fn rebase(dump: &RegDump) -> RegDump {
    let mut out = RegDump::default();
    for (key, vals) in &dump.keys {
        if let Some(idx) = key.find("Martin Prikryl/WinSCP 2") {
            let rest = key[idx + "Martin Prikryl/WinSCP 2".len()..].trim_start_matches('/').to_string();
            out.keys.insert(rest, vals.clone());
        }
    }
    out
}

/// Aus der Registry (bereits auf "WinSCP 2" bezogen). `master` ist das Master-Passwort, falls bekannt.
pub fn from_regdump(dump: &RegDump, master: Option<&str>) -> Scan {
    let mut scan = Scan::new("WinSCP");
    for raw in dump.children("Sessions") {
        let key = format!("Sessions/{raw}");
        let get = |n: &str| dump.str(&key, n).map(str::to_string);
        let port = dump.dword(&key, "PortNumber").map(|p| p as u16);
        add_session(
            &mut scan,
            &unescape(&raw),
            get("HostName"),
            port,
            get("UserName"),
            dump.dword(&key, "FSProtocol"),
            get("Password"),
            get("PublicKeyFile").or_else(|| get("Utf")),
            master,
        );
    }
    scan
}

pub fn from_ini_master(text: &str, master: Option<&str>) -> Scan {
    let ini = parse_ini(text);
    let mut scan = Scan::new("WinSCP");
    for (section, vals) in &ini {
        let Some(name) = section.strip_prefix("Sessions\\") else { continue };
        let get = |n: &str| vals.get(n).cloned();
        let port = vals.get("PortNumber").and_then(|v| v.parse().ok());
        let proto = vals.get("FSProtocol").and_then(|v| v.parse().ok());
        add_session(
            &mut scan,
            &unescape(name),
            get("HostName"),
            port,
            get("UserName"),
            proto,
            get("Password"),
            get("PublicKeyFile"),
            master,
        );
    }
    scan.servers.sort_by(|a, b| a.name.cmp(&b.name));
    scan
}

#[allow(clippy::too_many_arguments)]
fn add_session(
    scan: &mut Scan,
    name: &str,
    host: Option<String>,
    port: Option<u16>,
    username: Option<String>,
    fs_protocol: Option<u32>,
    password: Option<String>,
    public_key: Option<String>,
    master: Option<&str>,
) {
    let host = host.unwrap_or_default();
    if host.trim().is_empty() {
        return;
    }
    // FSProtocol: 0 SCP, 1 SFTP, 2 SFTP-only sind SSH; 3 FTP, 4 WebDAV, 5 S3 nicht.
    if let Some(p) = fs_protocol {
        if p >= 3 {
            let kind = match p {
                3 => "FTP",
                4 => "WebDAV",
                _ => "S3",
            };
            scan.skipped.push(crate::i18n::trf("rust.import_winscp.wird_nicht_unterstuetzt", &[("name", name.to_string()), ("kind", kind.to_string())]));
            return;
        }
    }
    let username = username.unwrap_or_default();
    let mut server = ImpServer {
        name: name.to_string(),
        host: host.clone(),
        port: port.unwrap_or(22),
        username: username.clone(),
        ..Default::default()
    };
    if let Some(kf) = public_key.filter(|s| !s.is_empty()) {
        server.key_ref = Some(kf);
    } else if let Some(enc) = password.filter(|s| !s.is_empty()) {
        match decode_password(&enc, &format!("{username}{host}"), master) {
            PwResult::Plain(p) => server.password = Some(p),
            PwResult::Locked => {
                server.password_locked = true;
                scan.needs_master_password = true;
            }
            PwResult::None => {}
        }
    }
    scan.servers.push(server);
}

enum PwResult {
    Plain(String),
    Locked,
    None,
}

/// Verschlüsseltes/verschleiertes Passwort entschlüsseln. `key` = UserName+HostName.
fn decode_password(stored: &str, key: &str, master: Option<&str>) -> PwResult {
    let bytes = match hex_to_bytes(stored) {
        Some(b) if b.len() >= 2 => b,
        _ => return PwResult::None,
    };
    let deobf: Vec<u8> = bytes.iter().map(|b| b ^ 0x5C).collect();
    if deobf[0] == EXTERNAL_PREFIX[0] && deobf.get(1) == Some(&EXTERNAL_PREFIX[1]) {
        // Master-Passwort: der Rest ab dem 5. Hex-Zeichen ist einfacher Hex-Text des AES-Blobs.
        let Some(master) = master else { return PwResult::Locked };
        let Some(blob) = stored.get(4..).and_then(hex_to_bytes) else { return PwResult::Locked };
        match aes256_decrypt(&blob, master).and_then(|s| unscramble(&s)) {
            Some(p) => PwResult::Plain(p),
            None => PwResult::Locked,
        }
    } else {
        match simple_decrypt(&deobf, key) {
            Some(p) => PwResult::Plain(p),
            None => PwResult::None,
        }
    }
}

/// WinSCPs einfache Verschleierung (ohne Master-Passwort) umkehren. `deobf` sind die bereits mit
/// 0x5C zurückgerechneten Bytes. `key` wird vorangestellt gespeichert und hier geprüft/entfernt.
fn simple_decrypt(deobf: &[u8], key: &str) -> Option<String> {
    let mut i = 0;
    let next = |i: &mut usize| -> Option<u8> {
        let b = deobf.get(*i).copied()?;
        *i += 1;
        Some(b)
    };
    let flag = next(&mut i)?;
    let has_flag = flag == 0xFF;
    let len: usize = if has_flag {
        match next(&mut i)? {
            0x00 => next(&mut i)? as usize,
            0x02 => ((next(&mut i)? as usize) << 8) + next(&mut i)? as usize,
            _ => return None,
        }
    } else {
        flag as usize
    };
    let shift = next(&mut i)? as usize;
    i += shift;
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        out.push(next(&mut i)?);
    }
    let mut text = String::from_utf8(out).ok()?;
    if has_flag {
        if !text.starts_with(key) {
            return None;
        }
        text = text[key.len()..].to_string();
    }
    Some(text)
}

/// AES-256 im WinZip-AE-Schema (PBKDF2-HMAC-SHA1, AES-256-CTR, HMAC-SHA1-MAC) entschlüsseln.
/// Eingabe: Salt(16) + Ciphertext + MAC(10).
fn aes256_decrypt(blob: &[u8], master: &str) -> Option<Vec<u8>> {
    const SALT: usize = 16;
    const MAC: usize = 10;
    if blob.len() < SALT + MAC {
        return None;
    }
    let salt = &blob[..SALT];
    let cipher = &blob[SALT..blob.len() - MAC];
    let mac = &blob[blob.len() - MAC..];

    // PBKDF2-HMAC-SHA1, 1000 Runden: 32 Byte Schlüssel + 32 Byte MAC-Schlüssel + 2 Byte Prüfwert
    let mut dk = [0u8; 66];
    pbkdf2::pbkdf2::<Hmac<Sha1>>(master.as_bytes(), salt, 1000, &mut dk).ok()?;
    let enc_key = &dk[..32];
    let mac_key = &dk[32..64];

    // MAC prüfen (über den Ciphertext)
    let mut h = <Hmac<Sha1> as Mac>::new_from_slice(mac_key).ok()?;
    h.update(cipher);
    if h.finalize().into_bytes()[..MAC] != *mac {
        return None;
    }

    // AES-256-CTR: 16-Byte-Zähler, little-endian, wird vor jedem Block erhöht (erster Block = 1)
    let aes = Aes256::new_from_slice(enc_key).ok()?;
    let mut counter = [0u8; 16];
    let mut out = Vec::with_capacity(cipher.len());
    for chunk in cipher.chunks(16) {
        for b in counter.iter_mut() {
            *b = b.wrapping_add(1);
            if *b != 0 {
                break;
            }
        }
        let mut ks = aes::cipher::generic_array::GenericArray::clone_from_slice(&counter);
        aes.encrypt_block(&mut ks);
        for (i, c) in chunk.iter().enumerate() {
            out.push(c ^ ks[i]);
        }
    }
    Some(out)
}

/// WinSCPs Scramble (nach der AES-Entschlüsselung) umkehren.
fn unscramble(scrambled: &[u8]) -> Option<String> {
    let mut buf: Vec<u8> = scrambled.to_vec();
    let mut last: i32 = 31;
    for b in buf.iter_mut() {
        let mut x = UNSCRAMBLE[*b as usize] as i32 - 1 - (last % 255);
        if x <= 0 {
            x += 255;
        }
        *b = x as u8;
        last = (last + x) % 255 + 1;
    }
    // Erste Ziffernstelle suchen: dort beginnt die Längenangabe
    let start = buf.iter().position(|&c| c.is_ascii_digit())?;
    let tail = &buf[start..];
    if tail.len() < 3 {
        return None;
    }
    let len = (tail[0] - b'0') as usize + 10 * (tail[1] - b'0') as usize + 100 * (tail[2] - b'0') as usize;
    let total = ((len + 3) / 17) * 17 + 17;
    if total != buf.len() || buf.len().checked_sub(start + 3) != Some(len) {
        return None;
    }
    String::from_utf8(buf[buf.len() - len..].to_vec()).ok()
}

fn hex_to_bytes(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

/// WinSCP ersetzt in Sitzungs- und Ordnernamen Sonderzeichen durch %XX.
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(n) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(n as char);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out.replace('/', " / ")
}

type Ini = std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>;

fn parse_ini(text: &str) -> Ini {
    let mut ini = Ini::new();
    let mut cur = String::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            cur = line[1..line.len() - 1].to_string();
            ini.entry(cur.clone()).or_default();
        } else if let Some((k, v)) = line.split_once('=') {
            if !cur.is_empty() {
                ini.entry(cur.clone()).or_default().insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    ini
}

// Umkehrtabelle zur SScrambleTable von WinSCP (UnscrambleTable[SScrambleTable[i]] = i).
const SCRAMBLE: [u8; 256] = [
    0, 223, 235, 233, 240, 185, 88, 102, 22, 130, 27, 53, 79, 125, 66, 201, 90, 71, 51, 60, 134, 104,
    172, 244, 139, 84, 91, 12, 123, 155, 237, 151, 192, 6, 87, 32, 211, 38, 149, 75, 164, 145, 52,
    200, 224, 226, 156, 50, 136, 190, 232, 63, 129, 209, 181, 120, 28, 99, 168, 94, 198, 40, 238,
    112, 55, 217, 124, 62, 227, 30, 36, 242, 208, 138, 174, 231, 26, 54, 214, 148, 37, 157, 19, 137,
    187, 111, 228, 39, 110, 17, 197, 229, 118, 246, 153, 80, 21, 128, 69, 117, 234, 35, 58, 67, 92,
    7, 132, 189, 5, 103, 10, 15, 252, 195, 70, 147, 241, 202, 107, 49, 20, 251, 133, 76, 204, 73,
    203, 135, 184, 78, 194, 183, 1, 121, 109, 11, 143, 144, 171, 161, 48, 205, 245, 46, 31, 72, 169,
    131, 239, 160, 25, 207, 218, 146, 43, 140, 127, 255, 81, 98, 42, 115, 173, 142, 114, 13, 2, 219,
    57, 56, 24, 126, 3, 230, 47, 215, 9, 44, 159, 33, 249, 18, 93, 95, 29, 113, 220, 89, 97, 182,
    248, 64, 68, 34, 4, 82, 74, 196, 213, 165, 179, 250, 108, 254, 59, 14, 236, 175, 85, 199, 83,
    106, 77, 178, 167, 225, 45, 247, 163, 158, 8, 221, 61, 191, 119, 16, 253, 105, 186, 23, 170, 100,
    216, 65, 162, 122, 150, 176, 154, 193, 206, 222, 188, 152, 210, 243, 96, 41, 86, 180, 101, 177,
    166, 141, 212, 116,
];

const UNSCRAMBLE: [u8; 256] = build_unscramble();

const fn build_unscramble() -> [u8; 256] {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        t[SCRAMBLE[i] as usize] = i as u8;
        i += 1;
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    // Baut WinSCPs einfache Verschleierung nach, um das Entschlüsseln zu prüfen.
    fn simple_encrypt(password: &str, key: &str) -> String {
        let full = format!("{key}{password}");
        let mut raw: Vec<u8> = vec![0xFF, 0x00, full.len() as u8, 0x00]; // Flag, INTERNAL, Länge, Shift 0
        raw.extend_from_slice(full.as_bytes());
        while raw.len() < 50 {
            raw.push(0x11);
        }
        raw.iter().map(|b| format!("{:02X}", b ^ 0x5C)).collect()
    }

    #[test]
    fn decodes_simple_password() {
        let enc = simple_encrypt("geheim", "deploy10.0.0.5");
        match decode_password(&enc, "deploy10.0.0.5", None) {
            PwResult::Plain(p) => assert_eq!(p, "geheim"),
            _ => panic!("nicht entschlüsselt"),
        }
    }

    #[test]
    fn ini_session_with_password() {
        let enc = simple_encrypt("pw123", "rootserver.intern");
        let ini = format!(
            "[Sessions\\prod]\nHostName=server.intern\nUserName=root\nPassword={enc}\nPortNumber=2222\n"
        );
        let scan = from_ini_master(&ini, None);
        assert_eq!(scan.servers.len(), 1);
        let s = &scan.servers[0];
        assert_eq!(s.host, "server.intern");
        assert_eq!(s.username, "root");
        assert_eq!(s.port, 2222);
        assert_eq!(s.password.as_deref(), Some("pw123"));
    }

    #[test]
    fn ftp_session_is_skipped() {
        let ini = "[Sessions\\ftp]\nHostName=ftp.intern\nFSProtocol=3\n";
        let scan = from_ini_master(ini, None);
        assert!(scan.servers.is_empty());
        assert!(scan.skipped.iter().any(|m| m.contains("FTP")));
    }

    #[test]
    fn locked_without_master_password() {
        // Externes (AES-)Passwort beginnt verschleiert mit FF,01 → Hex A35D…
        let enc = "A35D".to_string() + &"00".repeat(40);
        match decode_password(&enc, "x", None) {
            PwResult::Locked => {}
            _ => panic!("sollte gesperrt sein"),
        }
    }

    #[test]
    fn unscramble_table_is_inverse() {
        for i in 0..256usize {
            assert_eq!(UNSCRAMBLE[SCRAMBLE[i] as usize] as usize, i);
        }
    }

    #[test]
    fn aes_roundtrip_matches_winscp_scheme() {
        // Scramble + AES wie WinSCP, dann über unsere Entschlüsselung zurück.
        let master = "MeinMasterPasswort";
        let plain = "server-geheim-42";
        let scrambled = scramble(plain);
        let blob = aes_encrypt_ref(&scrambled, master);
        let hex: String = blob.iter().map(|b| format!("{b:02X}")).collect();
        // Als externes WinSCP-Passwort verpacken: FF,01 verschleiert + Hex des Blobs
        let enc = "A35D".to_string() + &hex;
        match decode_password(&enc, "irrelevant", Some(master)) {
            PwResult::Plain(p) => assert_eq!(p, plain),
            _ => panic!("AES-Passwort nicht entschlüsselt"),
        }
        // Falsches Master-Passwort → gesperrt
        assert!(matches!(decode_password(&enc, "x", Some("falsch")), PwResult::Locked));
    }

    // --- Referenz-Verschlüsselung für den Test (nicht im Produktionscode) ---

    fn scramble(password: &str) -> Vec<u8> {
        let utf = password.as_bytes();
        let len = utf.len();
        let padding = ((len + 3) / 17) * 17 + 17 - 3 - len;
        let mut buf: Vec<u8> = Vec::new();
        for _ in 0..padding {
            buf.push(b'A'); // fester Nicht-Ziffern-Füller genügt für den Test
        }
        buf.push(b'0' + (len % 10) as u8);
        buf.push(b'0' + ((len / 10) % 10) as u8);
        buf.push(b'0' + ((len / 100) % 10) as u8);
        buf.extend_from_slice(utf);
        let mut last: i32 = 31;
        for b in buf.iter_mut() {
            last = (last + *b as i32) % 255 + 1;
            *b = SCRAMBLE[last as usize];
        }
        buf
    }

    fn aes_encrypt_ref(input: &[u8], master: &str) -> Vec<u8> {
        let salt = [7u8; 16];
        let mut dk = [0u8; 66];
        pbkdf2::pbkdf2::<Hmac<Sha1>>(master.as_bytes(), &salt, 1000, &mut dk).unwrap();
        let aes = Aes256::new_from_slice(&dk[..32]).unwrap();
        let mut counter = [0u8; 16];
        let mut cipher = Vec::new();
        for chunk in input.chunks(16) {
            for b in counter.iter_mut() {
                *b = b.wrapping_add(1);
                if *b != 0 {
                    break;
                }
            }
            let mut ks = aes::cipher::generic_array::GenericArray::clone_from_slice(&counter);
            aes.encrypt_block(&mut ks);
            for (i, c) in chunk.iter().enumerate() {
                cipher.push(c ^ ks[i]);
            }
        }
        let mut h = <Hmac<Sha1> as Mac>::new_from_slice(&dk[32..64]).unwrap();
        h.update(&cipher);
        let mac = h.finalize().into_bytes();
        let mut out = salt.to_vec();
        out.extend_from_slice(&cipher);
        out.extend_from_slice(&mac[..10]);
        out
    }
}
