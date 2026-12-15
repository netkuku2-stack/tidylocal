import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
// Bundled locally so TidyLocal stays fully offline — no remote font CDN.
import "@fontsource-variable/inter";
import "@/index.css";
import App from "@/App";

const rootElement = document.getElementById("root");
if (!rootElement) throw new Error("TidyLocal: root element not found");

createRoot(rootElement).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
