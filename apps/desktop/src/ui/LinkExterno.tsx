import { useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Menu } from "@mantine/core";
import { urlExternaSegura } from "./links";
import { useT } from "./i18n";

export function LinkExterno({ url, children, ariaLabel, className }: {
  url: string; children?: ReactNode; ariaLabel?: string; className?: string;
}) {
  const t = useT();
  const [menu, setMenu] = useState(false);
  const [error, setError] = useState(false);
  if (!urlExternaSegura(url)) return <>{children ?? url}</>;
  const open = () => {
    setError(false);
    void invoke("open_external_url", { url }).catch(() => setError(true));
  };
  const copy = () => {
    void navigator.clipboard.writeText(url).then(() => setError(false)).catch(() => setError(true));
  };
  return <span style={{ overflowWrap: "anywhere" }}>
    <Menu opened={menu} onChange={setMenu} withinPortal position="bottom-start">
      <Menu.Target><a href={url} title={url} aria-label={ariaLabel ?? url} className={className}
        style={{ overflowWrap: "anywhere" }}
        onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); setMenu(true); }}
        onClick={(e) => { e.preventDefault(); e.stopPropagation(); open(); }}
        onAuxClick={(e) => { if (e.button === 1) { e.preventDefault(); open(); } }}
      >{children ?? url}</a></Menu.Target>
      {/* O menu fica num portal: sem isto, o clique nele fecharia o popover que contém o link. */}
      <Menu.Dropdown onMouseDown={(e) => e.stopPropagation()} onTouchStart={(e) => e.stopPropagation()}><Menu.Item onClick={open}>{t("Abrir")}</Menu.Item>
        <Menu.Item onClick={copy}>{t("Copiar link")}</Menu.Item></Menu.Dropdown>
    </Menu>
    {error && <span role="alert" style={{ display: "inline-block", marginInlineStart: 6 }}>
      {t("Não foi possível abrir o link")} · <button type="button" onClick={copy}>{t("Copiar link")}</button>
    </span>}
  </span>;
}
