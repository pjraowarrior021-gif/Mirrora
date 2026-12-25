import "@fontsource-variable/manrope";
import "@fontsource-variable/jetbrains-mono";
import "./index.css";
import * as React from "react";
import { createRoot } from "react-dom/client";
import App from "./App";

const container = document.getElementById("root");
if (!container) throw new Error("MIRRORA root element is missing from index.html.");

createRoot(container).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
