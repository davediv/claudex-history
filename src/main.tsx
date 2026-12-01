import React from "react";
import ReactDOM from "react-dom/client";
import "./ui/tokens.css";
import "./ui/base.css";
import "./ui/components.css";
import { QuickSearch } from "./panel/QuickSearch";
import { AppShell } from "./shell/AppShell";
import { applyTheme, cachedTheme } from "./settings/theme";

// Paint the first frame in the theme last chosen, while settings load.
applyTheme(cachedTheme());

// The quick-search panel is its own window on the same page; the core
// names its view (US-18). `#panel` opens it in a browser, on the mock.
const view =
  (window as { __CLAUDEX_VIEW__?: string }).__CLAUDEX_VIEW__ ??
  (window.location.hash === "#panel" ? "panel" : "main");
if (view === "panel") document.documentElement.classList.add("panel-view");

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {view === "panel" ? <QuickSearch /> : <AppShell />}
  </React.StrictMode>,
);
