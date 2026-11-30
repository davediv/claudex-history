import React from "react";
import ReactDOM from "react-dom/client";
import "./ui/tokens.css";
import "./ui/base.css";
import "./ui/components.css";
import { AppShell } from "./shell/AppShell";
import { applyTheme, cachedTheme } from "./settings/theme";

// Paint the first frame in the theme last chosen, while settings load.
applyTheme(cachedTheme());

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <AppShell />
  </React.StrictMode>,
);
