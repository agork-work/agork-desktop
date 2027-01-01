import React from "react";
import ReactDOM from "react-dom/client";
import { MantineProvider } from "@mantine/core";
import "@mantine/core/styles.css";
import "@mantine/spotlight/styles.css";
import "./ui/themes.css";
import "./ui/componentes.css";
import App from "./App";
import { iniciarBrilho } from "./ui/brilho";
import { Inicializacao } from "./ui/Inicializacao";
import { plataforma } from "./ui/plataforma";
import { temaMantine } from "./ui/tema-mantine";

document.documentElement.dataset.agorkPlatform = plataforma();
iniciarBrilho();

window.addEventListener("contextmenu", (event) => {
  event.preventDefault();
});

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <MantineProvider theme={temaMantine}>
      <Inicializacao><App /></Inicializacao>
    </MantineProvider>
  </React.StrictMode>,
);
