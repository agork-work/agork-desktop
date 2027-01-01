const BOTOES = ".mantine-Button-root, .mantine-ActionIcon-root, .mantine-NavLink-root, .agork-repo, .agork-project-switch";
const ALCANCE = 90;
const MAX_VIZINHOS = 12;

/**
 * Ilumina o botão sob o cursor e os irmãos próximos. Um só ouvinte, no máximo uma leitura de
 * layout por quadro, e nada acontece quando o cursor está fora de um grupo de botões.
 */
export function iniciarBrilho(): void {
  if (!window.matchMedia("(hover: hover) and (pointer: fine)").matches) return;
  const semMovimento = window.matchMedia("(prefers-reduced-motion: reduce)");
  let acesos = new Set<HTMLElement>();
  let quadro = 0;
  let ultimo: PointerEvent | null = null;

  const apagar = (manter?: Set<HTMLElement>) => {
    for (const botao of acesos) {
      if (manter?.has(botao)) continue;
      botao.removeAttribute("data-brilho");
      botao.style.removeProperty("--brilho-x");
      botao.style.removeProperty("--brilho-y");
    }
    acesos = manter ?? new Set();
  };

  const atualizar = () => {
    quadro = 0;
    const evento = ultimo;
    // Com botão pressionado pode ser arrasto de divisor: não competir por quadros.
    if (!evento || evento.buttons !== 0 || semMovimento.matches || !(evento.target instanceof Element)) return apagar();
    const alvo = evento.target.closest<HTMLElement>(BOTOES);
    const grupo = alvo?.parentElement ?? evento.target;
    const candidatos: HTMLElement[] = alvo ? [alvo] : [];
    const inicio = alvo ? Math.max(0, Array.prototype.indexOf.call(grupo.children, alvo) - MAX_VIZINHOS / 2) : 0;
    for (let i = inicio; i < Math.min(grupo.children.length, inicio + MAX_VIZINHOS); i += 1) {
      const filho = grupo.children[i];
      if (filho !== alvo && filho instanceof HTMLElement && filho.matches(BOTOES)) candidatos.push(filho);
    }
    if (candidatos.length === 0) return apagar();

    // Todas as leituras antes das escritas, para não forçar layout duas vezes.
    const caixas = candidatos.map((botao) => botao.getBoundingClientRect());
    const proximos = new Set<HTMLElement>();
    candidatos.forEach((botao, i) => {
      const caixa = caixas[i];
      const dx = Math.max(caixa.left - evento.clientX, 0, evento.clientX - caixa.right);
      const dy = Math.max(caixa.top - evento.clientY, 0, evento.clientY - caixa.bottom);
      if (botao.matches(":disabled, [data-disabled]") || Math.hypot(dx, dy) > ALCANCE) return;
      botao.style.setProperty("--brilho-x", `${Math.round(evento.clientX - caixa.left)}px`);
      botao.style.setProperty("--brilho-y", `${Math.round(evento.clientY - caixa.top)}px`);
      botao.setAttribute("data-brilho", "");
      proximos.add(botao);
    });
    apagar(proximos);
  };

  const agendar = (evento: PointerEvent | null) => {
    ultimo = evento;
    if (!quadro) quadro = requestAnimationFrame(atualizar);
  };
  document.addEventListener("pointermove", agendar, { passive: true });
  document.documentElement.addEventListener("pointerleave", () => agendar(null));
}
