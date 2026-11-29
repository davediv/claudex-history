import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { backend, BackendContext } from "./bridge";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <BackendContext value={backend}>
      <App />
    </BackendContext>
  </React.StrictMode>,
);
