# Release Media (Screenshots de UI)

Coloque aqui as capturas de tela de mudanças de UI para cada versão no padrão:

- `v<versao>-<descricao>.png` (ex.: `v0.3.0-quality-gate.png`)

O script `apps/desktop/scripts/generate-release-notes.mjs` detecta automaticamente as imagens que começam com `v<versao>-` neste diretório e gera referências Markdown apontando para a URL remota no GitHub (`raw.githubusercontent.com`), mantendo o bundle do app leve (sem embutir imagens no projeto).
