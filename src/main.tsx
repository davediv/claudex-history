import React from "react";
import ReactDOM from "react-dom/client";
import "./ui/tokens.css";
import "./ui/base.css";
import "./ui/components.css";
import App from "./App";
import { backend, BackendContext } from "./bridge";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <BackendContext value={backend}>
      <App />
    </BackendContext>
  </React.StrictMode>,
);
