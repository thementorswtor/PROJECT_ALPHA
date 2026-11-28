<p align="center"><img src="launcher/assets/resource_splash.png" alt="Project Alpha" width="100%"></p>

<p align="center"><a href="https://discord.gg/YhvqMpd7d"><b>Discord do Project Alpha</b></a> · <a href="https://github.com/thementorswtor/PROJECT_ALPHA">GitHub</a></p>

# Project Alpha

**VIctory-NVIDIA ajustado para placas NVIDIA de 8 GB e PCs com 16 GB de RAM.**

[English](README.md) · Português (BR)

> **Este repositório não contém arquivos do jogo, chaves nem arquivos da NVIDIA.** Você precisa da sua própria cópia do
> jogo. Os arquivos do DLSS são baixados direto da NVIDIA pelo `Get-NVIDIA-DLSS.cmd`.

Fork do [trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) (base `9ce3cf9`), testado num
PC com **RTX 4060 8 GB, 16 GB de RAM DDR5, i5-14600KF e Windows 11**.

---

## Por que este fork existe

Em PCs com placa de 8 GB e 16 GB de RAM, o VIctory-NVIDIA original fecha em poucos minutos. Medindo no PC acima, todos os
crashes tinham a mesma raiz:

1. a memória de vídeo (VRAM) passa do orçamento da placa;
2. o Windows joga o excesso na memória compartilhada com a GPU, que é **RAM travada**;
3. a RAM acaba e o jogo cai de um destes jeitos:
   - a GPU trava (`0x887A0006`);
   - o driver da NVIDIA quebra ao compilar uma pipeline;
   - uma lista de comandos não consegue fechar (`0x8007000E`, memória insuficiente).

**Series X, ray tracing e Frame Generation pioram muito** esse quadro em PCs dessa classe.

## O que o Project Alpha adiciona

Cada melhoria pode ser desligada pelo switch indicado.

| Melhoria | Switch (padrão) | Efeito medido |
|---|---|---|
| **Orçamento de VRAM ativo**: lê o uso real da placa (`QueryVideoMemoryInfo` + aviso de mudança de orçamento) e passa por três estados: Folga / Apertado / Estourado | `VICTORY_VRAM_BUDGET` (ligado) | a placa fica no limite, em vez de ~0,9 GB acima |
| **Redução de mips em vez de texturas pretas**: 0, 1 ou 2 níveis conforme o orçamento, ou fixo | `VICTORY_TEXTURE_MIP_DROP` (automático) | ~4 GB de texturas a menos com 1 nível |
| **Toda textura com pelo menos o mip pequeno**: nunca mais textura preta | `VICTORY_TILES_TAIL_ALWAYS` (ligado) | fim das texturas pretas |
| **Devolução de blocos de textura quase vazios** | `VICTORY_POOL_DRAIN` (ligado) | |
| **Prioridade de residência por uso**: blocos vazios saem da VRAM quando estoura | `VICTORY_RESIDENCY_PRIORITY` (**experimental**; o launcher desliga) | |
| **Liberação de memória de emergência**: segura (respeita a margem da GPU), com mínimo garantido e espaçamento; novas tentativas ao criar e fechar listas | `VICTORY_EMERGENCY_RECLAIM`, `VICTORY_RECLAIM_BACKOFF`, `VICTORY_PRELUDE_RETRY` (ligados) | |
| **Pipelines compiladas uma por vez quando a RAM está no limite** (protege o driver) | `VICTORY_PIPELINE_RAM_GATE` (ligado) | |
| **Janelas da memória do jogo na VRAM via ReBAR** em PCs com até 20 GB de RAM | `VICTORY_WINDOWS_BAR_MB` (1024 nesses PCs) | ~1 GB a menos de RAM travada |
| **Reserva de render targets de 1.536 MB no Series S**: a de 3.072 MB segurava ~1,9 GB para alvos que nunca vinham | `VICTORY_CARD_ROOM_FOR_TARGETS_MB` | texturas param de esperar |
| **Raios sempre "erram" com o ray tracing desligado**: sem granulado de estruturas não construídas | `VICTORY_RT_MISS` (ligado) | fim do granulado |
| **Biblioteca de pipelines própria** | `VICTORY_LIBRARY_OWN` (ligado) | sem recompilar a cada partida |
| **Fast boot, slots de save, registro de frames e arquivo de teclas**: para benchmarks A/B repetíveis | `VICTORY_FAST_BOOT`, `VICTORY_SAVE_SLOT`, `VICTORY_CAPTURE_LOG` (desligados) | |
| **launcher-sp**: launcher com detecção do PC e configuração automática | — | |

### Resultados (RTX 4060 8 GB / 16 GB, Series S, DLSS Desempenho, sem Frame Generation, sem ray tracing)

- **26–28 fps no mundo** com o orçamento de VRAM ligado (o original ficava em ~13–17 fps quando a VRAM estourava).
- **Cutscenes estáveis em 30 fps**, o teto do próprio jogo.

### Estado atual

As builds `f728a52`–`92c2e25` podiam fechar com `0x887A0001` (chamada inválida) depois de alguns minutos. Uma
bisseção com o benchmark mostrou que o culpado era o limite de texturas por frame (`f728a52`), já revertido em
`18b0aab`. **A nova verificação no jogo ainda está pendente.**

---

## Requisitos

- Windows 10 ou 11 de 64 bits
- Placa NVIDIA RTX. Com 8 GB de VRAM, use o perfil **Series S**.
- 16 GB de RAM no mínimo. **32 GB é o recomendado**, e com isso abrem-se Frame Generation e ray tracing.
- Arquivo de paginação de 16 GB ou mais (de preferência num SSD)
- HAGS ligado no Windows (Configurações → Sistema → Tela → Elementos gráficos), necessário para a Frame Generation
- A sua própria cópia do jogo (pasta com `game_scarlett_master.exe`)
- [Rust](https://rustup.rs) e as ferramentas de build do Visual Studio com o Windows SDK, para compilar

## Como jogar

1. **Compile uma vez**, na pasta do repositório:
   ```powershell
   cargo build --release -p victory --locked
   ```
   O Agility SDK (`D3D12\D3D12Core.dll`) precisa estar ao lado do `victory.exe`. Veja a parte em inglês do
   README do VIctory-NVIDIA, abaixo do original.
2. **Baixe o DLSS uma vez:** dê duplo clique em `Get-NVIDIA-DLSS.cmd`.
3. **Abra o launcher:** dê duplo clique em **`launcher-sp\launcher-sp.cmd`**. Ele:
   - detecta a GPU, a VRAM, a RAM, a CPU, o HAGS e o ReBAR;
   - escolhe o perfil, o modo do DLSS, a Frame Generation, o ray tracing e a redução de mips para o seu PC, cada um com
     o motivo;
   - avisa sobre programas que estão ocupando RAM (e fecha só com a sua confirmação);
   - explica em português por que o jogo fechou, se fechar.

   Tudo pode ser alterado à mão. "Restaurar recomendado" volta às escolhas automáticas.

### Configuração automática do launcher

| Seu PC | O launcher escolhe |
|---|---|
| VRAM ≤ 10 GB **ou** RAM ≤ 24 GB | Series S |
| RTX com 8 GB / 12 GB / mais | DLSS Desempenho / Equilibrado / Qualidade |
| RTX 40/50 + HAGS + RAM ≥ 32 GB + VRAM ≥ 12 GB | Frame Generation disponível |
| VRAM ≥ 16 GB + RAM ≥ 32 GB | ray tracing disponível |
| VRAM ≤ 8 GB com RAM ≤ 16 GB | redução de 1 mip fixa |
| VRAM ≤ 6 GB | redução de 2 mips |

### Menu F1 no jogo

- **SAVE FOR NEXT START:** guarda as escolhas em `victory-settings.txt`, na pasta do repositório.
- **SAVE AND RESTART NOW:** reinicia o jogo pelo launcher já com as escolhas novas.

Para voltar ao padrão, apague o `victory-settings.txt`.

---

## Solução de problemas

| O launcher diz / o log mostra | O que fazer |
|---|---|
| **Falta de RAM** (`0x8007000E`, `memory.load_percent` alto) | feche Chrome, Discord e similares; use Series S; desligue Frame Generation e ray tracing |
| **GPU travou** (`0x887A0006`) | a VRAM estourou: use Series S, deixe a redução de mips no automático ou em 1, desligue o ray tracing |
| **Erro de comando da GPU** (`0x887A0001` / `0x887A0005`) | atualize para o `main` mais recente; se continuar, abra uma issue com os logs |
| **Fechado / perdeu o foco** | o jogo encerra quando a janela perde o foco: evite Alt+Tab e clicar fora da janela |
| Objetos ou superfícies faltando no começo | é a primeira compilação das pipelines; na segunda partida melhora |

Os logs ficam em `%LOCALAPPDATA%\victory\logs\` (`play-vn-<data>.err.log`). Junte esse arquivo e o
`switches.txt` da mesma sessão ao relatar um problema.

---

## Comunidade

Dúvidas, testes e novidades no **[Discord do Project Alpha](https://discord.gg/YhvqMpd7d)**.

<p align="center"><img src="launcher/assets/resource_480.png" alt="Project Alpha" width="360"></p>

## Créditos

- **Base:** [trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) e todos os que ele credita.
- **Código e ideias portados**, com crédito em cada commit:
  - [ZigZagBoi1/ScarlettPort](https://github.com/ZigZagBoi1/ScarlettPort): fast boot, benchmark, pool e novas tentativas de prelúdios.
  - [crossducking/RAZDA4A-XEN](https://github.com/crossducking/RAZDA4A-XEN): liberação de memória de emergência.
  - [readmet3xt-lab/foxhound](https://github.com/readmet3xt-lab/foxhound): reserva de render targets no Series S.
  - O fork para RTX 3070 do [Op-lite/victory-scarlett](https://github.com/Op-lite/victory-scarlett): redução de mips, devolução de blocos e `RT_MISS`.
  - [fxceless/victory-fork](https://github.com/fxceless/victory-fork) e [Marvisak/VIctory](https://github.com/Marvisak/VIctory).
- **Inspiração:** o renderizador de PC da própria Rockstar (RAGE, RDR2 / GTA V Enhanced), modelo para o orçamento de VRAM e o mip de reserva.

## Licença

GPL-3.0-or-later, como o projeto original. Sem afiliação com a Rockstar Games, a Take-Two, a Microsoft nem a NVIDIA.
