import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { startServiceWorker } from "./push";
import { startRouter } from "./router";
import "./styles.css";

startRouter();
startServiceWorker();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
