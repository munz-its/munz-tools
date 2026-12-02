// SPDX-License-Identifier: GPL-3.0-only
// Unter Windows im Release kein Konsolenfenster öffnen.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    munz_ssh_lib::run()
}
