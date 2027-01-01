import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { qualityGateOverview } from "../api/quality-gate";
import type { ResumoGate } from "./estado-quality-gate";

export function useQualityOverview(roots: string[]) {
  const key = JSON.stringify([...roots].sort());
  const [results, setResults] = useState<ResumoGate[]>([]);
  const [loadedKey, setLoadedKey] = useState("");
  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let trailing: ReturnType<typeof setTimeout> | undefined;
    let sequence = 0;
    const load = () => {
      const request = ++sequence;
      void qualityGateOverview(JSON.parse(key) as string[], true).then((data) => {
        if (live && request === sequence) { setResults(data); setLoadedKey(key); }
      }).catch(console.error);
    };
    const schedule = () => {
      clearTimeout(timer);
      clearTimeout(trailing);
      timer = setTimeout(load, 350);
      trailing = setTimeout(load, 30_500);
    };
    load();
    const stops: (() => void)[] = [];
    for (const event of ["quality-gate-event", "quality-fix-event"]) {
      void listen(event, schedule).then((stop) => live ? stops.push(stop) : stop()).catch(console.error);
    }
    window.addEventListener("focus", schedule);
    window.addEventListener("agork:quality-code-changed", schedule);
    window.addEventListener("agork:git-refreshed", schedule);
    return () => {
      live = false;
      clearTimeout(timer);
      clearTimeout(trailing);
      stops.forEach((stop) => stop());
      window.removeEventListener("focus", schedule);
      window.removeEventListener("agork:quality-code-changed", schedule);
      window.removeEventListener("agork:git-refreshed", schedule);
    };
  }, [key]);
  const filtered = useMemo(() => results.filter((g) => roots.includes(g.projectRoot)), [results, key]); // roots are represented by key
  return { results: filtered, loaded: loadedKey === key, key };
}
