import React from "react";
import ReactDOM from "react-dom/client";
import "./ui/tokens.css";
import "./ui/base.css";
import "./ui/components.css";
import { AppShell } from "./shell/AppShell";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <AppShell />
  </React.StrictMode>,
);
