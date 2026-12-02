// SPDX-License-Identifier: GPL-3.0-only
import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-500.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import "@fontsource/ibm-plex-sans/latin-ext-400.css";
import "@fontsource/ibm-plex-sans/latin-ext-500.css";
import "@fontsource/ibm-plex-sans/latin-ext-600.css";
import "@fontsource/jetbrains-mono/latin-400.css";
import "@fontsource/jetbrains-mono/latin-700.css";
import "@fontsource/jetbrains-mono/latin-ext-400.css";
import "@fontsource/jetbrains-mono/latin-ext-700.css";
import "./styles.css";
import App from "./App";
import { GlobalUi } from "./ui/GlobalUi";

// Fokusrahmen nur bei Bedienung mit der Tab-Taste zeigen, nach Mausklicks nie
const root = document.documentElement;
window.addEventListener("keydown", (e) => e.key === "Tab" && root.classList.add("kbd"), true);
window.addEventListener("pointerdown", () => root.classList.remove("kbd"), true);

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
    <GlobalUi />
  </React.StrictMode>,
);
