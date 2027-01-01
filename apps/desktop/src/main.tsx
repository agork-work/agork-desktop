import React from "react";
import ReactDOM from "react-dom/client";
import { MantineProvider } from "@mantine/core";
import "@mantine/core/styles.css";
import "@mantine/spotlight/styles.css";
import "./ui/themes.css";
import App from "./App";
import { Inicializacao } from "./ui/Inicializacao";
import { plataforma } from "./ui/plataforma";

document.documentElement.dataset.agorkPlatform = plataforma();

window.addEventListener("contextmenu", (event) => {
  event.preventDefault();
});

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <MantineProvider>
      <Inicializacao><App /></Inicializacao>
    </MantineProvider>
  </React.StrictMode>,
);
