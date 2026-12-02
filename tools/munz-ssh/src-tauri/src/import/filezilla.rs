// SPDX-License-Identifier: GPL-3.0-only
//! FileZilla: sitemanager.xml. Nur SFTP-Einträge (Protocol 1) sind SSH, der Rest wird übersprungen.
//! Passwörter stehen base64-kodiert im Klartext. Mit Master-Passwort sind sie verschlüsselt
//! (encoding="crypt") und werden als gesperrt gemeldet.

use super::{ImpServer, Scan};
use base64::Engine;
use quick_xml::events::Event;
use quick_xml::Reader;

pub fn parse(xml: &str) -> Result<Scan, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut scan = Scan::new("FileZilla");

    // Ordnernamen als Stapel für die Gruppenzuordnung
    let mut folders: Vec<String> = Vec::new();
    let mut in_server = false;
    let mut cur = Server::default();
    let mut field: Option<String> = None;
    let mut pass_encoding: Option<String> = None;
    let mut pending_folder_name = false;

    let mut text = String::new();
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Err(e) => return Err(crate::i18n::trf("rust.import.filezilla_lesen", &[("err", e.to_string())])),
            Ok(Event::Eof) => break,
            Ok(Event::Start(e)) => {
                flush(&mut text, &mut pending_folder_name, &mut folders, &field, &mut cur, &pass_encoding);
                let name = local_name(&e);
                match name.as_str() {
                    "Server" => {
                        in_server = true;
                        cur = Server::default();
                    }
                    "Folder" => pending_folder_name = true,
                    "Pass" if in_server => {
                        pass_encoding = e
                            .attributes()
                            .flatten()
                            .find(|a| a.key.as_ref() == b"encoding")
                            .and_then(|a| String::from_utf8(a.value.to_vec()).ok());
                        field = Some("Pass".into());
                    }
                    other if in_server => field = Some(other.to_string()),
                    _ => {}
                }
            }
            // Seit quick-xml 0.38 kommen Entities (&amp; usw.) als eigene Ereignisse: Text sammeln
            Ok(Event::Text(t)) => text.push_str(&t.decode().unwrap_or_default()),
            Ok(Event::GeneralRef(r)) => {
                if let Ok(Some(c)) = r.resolve_char_ref() {
                    text.push(c);
                } else {
                    match r.decode().unwrap_or_default().as_ref() {
                        "amp" => text.push('&'),
                        "lt" => text.push('<'),
                        "gt" => text.push('>'),
                        "quot" => text.push('"'),
                        "apos" => text.push('\''),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(e)) => {
                flush(&mut text, &mut pending_folder_name, &mut folders, &field, &mut cur, &pass_encoding);
                let name = local_name_end(&e);
                match name.as_str() {
                    "Server" => {
                        in_server = false;
                        cur.group = folders.last().cloned();
                        std::mem::take(&mut cur).finish(&mut scan);
                        pass_encoding = None;
                    }
                    "Folder" => {
                        folders.pop();
                    }
                    _ => field = None,
                }
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(scan)
}

/// Gesammelten Text dem Ordnernamen oder dem offenen Feld zuordnen.
fn flush(
    text: &mut String,
    pending_folder_name: &mut bool,
    folders: &mut Vec<String>,
    field: &Option<String>,
    cur: &mut Server,
    pass_encoding: &Option<String>,
) {
    if text.is_empty() {
        return;
    }
    let t = std::mem::take(text);
    if *pending_folder_name {
        if !t.trim().is_empty() {
            folders.push(t.trim().to_string());
            *pending_folder_name = false;
        }
    } else if let Some(f) = field {
        cur.set(f, &t, pass_encoding.as_deref());
    }
}

#[derive(Default)]
struct Server {
    name: String,
    host: String,
    port: u16,
    user: String,
    protocol: Option<u8>,
    password: Option<String>,
    password_locked: bool,
    keyfile: Option<String>,
    group: Option<String>,
}

impl Server {
    fn set(&mut self, field: &str, text: &str, pass_encoding: Option<&str>) {
        match field {
            "Name" => self.name = text.trim().to_string(),
            "Host" => self.host = text.trim().to_string(),
            "Port" => self.port = text.trim().parse().unwrap_or(0),
            "User" => self.user = text.trim().to_string(),
            "Protocol" => self.protocol = text.trim().parse().ok(),
            "Keyfile" => self.keyfile = Some(text.trim().to_string()).filter(|s| !s.is_empty()),
            "Pass" => match pass_encoding {
                Some("base64") => {
                    self.password = base64::engine::general_purpose::STANDARD
                        .decode(text.trim())
                        .ok()
                        .and_then(|b| String::from_utf8(b).ok());
                }
                Some("crypt") => self.password_locked = true,
                _ => self.password = Some(text.to_string()).filter(|s| !s.is_empty()),
            },
            _ => {}
        }
    }

    fn finish(self, scan: &mut Scan) {
        if self.host.is_empty() {
            return;
        }
        let label = if self.name.is_empty() { self.host.clone() } else { self.name.clone() };
        // Protocol 1 = SFTP (SSH). Alles andere ist FTP/FTPS/Storj usw.
        if self.protocol != Some(1) {
            let kind = match self.protocol {
                Some(0) | None => "FTP",
                Some(3) | Some(4) | Some(5) => "FTPS",
                _ => "einen anderen Dienst",
            };
            scan.skipped.push(crate::i18n::trf("rust.import_filezilla.wird_nicht_unterstuetzt", &[("label", label.to_string()), ("kind", kind.to_string())]));
            return;
        }
        let mut server = ImpServer {
            name: label,
            host: self.host,
            port: if self.port == 0 { 22 } else { self.port },
            username: self.user,
            group: self.group,
            ..Default::default()
        };
        if let Some(kf) = self.keyfile {
            server.key_ref = Some(kf);
        } else if self.password_locked {
            server.password_locked = true;
            scan.needs_master_password = true;
        } else {
            server.password = self.password;
        }
        scan.servers.push(server);
    }
}

fn local_name(e: &quick_xml::events::BytesStart) -> String {
    String::from_utf8_lossy(e.local_name().as_ref()).to_string()
}
fn local_name_end(e: &quick_xml::events::BytesEnd) -> String {
    String::from_utf8_lossy(e.local_name().as_ref()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    #[test]
    fn parses_sftp_and_skips_ftp() {
        let pw = base64::engine::general_purpose::STANDARD.encode("geheim");
        let xml = format!(
            r#"<?xml version="1.0"?>
<FileZilla3>
 <Servers>
  <Folder>Kunden</Folder>
  <Server>
   <Host>sftp.intern</Host>
   <Port>2222</Port>
   <Protocol>1</Protocol>
   <User>deploy</User>
   <Pass encoding="base64">{pw}</Pass>
   <Name>Kunde A &amp; B</Name>
  </Server>
  <Server>
   <Host>ftp.intern</Host>
   <Protocol>0</Protocol>
   <Name>Alt-FTP</Name>
  </Server>
 </Servers>
</FileZilla3>"#
        );
        let scan = parse(&xml).unwrap();
        assert_eq!(scan.servers.len(), 1);
        let s = &scan.servers[0];
        assert_eq!(s.name, "Kunde A & B");
        assert_eq!(s.host, "sftp.intern");
        assert_eq!(s.port, 2222);
        assert_eq!(s.username, "deploy");
        assert_eq!(s.password.as_deref(), Some("geheim"));
        assert!(scan.skipped.iter().any(|m| m.contains("FTP")));
    }

    #[test]
    fn crypt_password_is_locked() {
        let xml = r#"<FileZilla3><Servers><Server>
   <Host>h</Host><Protocol>1</Protocol><User>u</User>
   <Pass encoding="crypt">xxx</Pass><Name>n</Name>
  </Server></Servers></FileZilla3>"#;
        let scan = parse(xml).unwrap();
        assert_eq!(scan.servers.len(), 1);
        assert!(scan.servers[0].password_locked);
        assert!(scan.needs_master_password);
    }
}
