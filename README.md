<p align="center">
  <img src="launcher/assets/resource_splash.png" alt="Project Alpha" width="100%">
</p>

<h1 align="center">Project Alpha</h1>

<p align="center">
  <b>Camada de compatibilidade Xbox Series → Windows, ajustada para placas NVIDIA de 8 GB e PCs com 16 GB de RAM.</b>
</p>

<p align="center">
  <a href="https://discord.gg/YhvqMpd7d"><img alt="Discord" src="https://img.shields.io/badge/Discord-Project%20Alpha-5865F2?logo=discord&logoColor=white"></a>
  <img alt="Licença GPL-3.0" src="https://img.shields.io/badge/licen%C3%A7a-GPL--3.0-blue">
  <img alt="Rust" src="https://img.shields.io/badge/feito%20em-Rust-orange?logo=rust">
  <img alt="Direct3D 12" src="https://img.shields.io/badge/API-Direct3D%2012-0078D4">
  <img alt="NVIDIA RTX" src="https://img.shields.io/badge/GPU-NVIDIA%20RTX-76B900?logo=nvidia&logoColor=white">
  <img alt="Windows" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?logo=windows">
</p>

<p align="center">
  <a href="#️-arquitetura">Arquitetura</a> ·
  <a href="#-o-que-o-project-alpha-muda">O que muda</a> ·
  <a href="#-como-jogar">Como jogar</a> ·
  <a href="#-launcher">Launcher</a> ·
  <a href="#-solução-de-problemas">Problemas</a> ·
  <a href="README.en.md">English</a>
</p>

> [!IMPORTANT]
> **Este repositório não contém nenhum arquivo de jogo, chave ou arquivo da NVIDIA.** É preciso ter a sua própria cópia
> do jogo, instalada a partir de uma cópia legítima. Os arquivos do DLSS são baixados direto da NVIDIA pelo
> `Get-NVIDIA-DLSS.cmd`.

---

## ✨ Em poucas palavras

O Project Alpha roda jogos de **Xbox Series** no **Windows**, traduzindo em tempo real o que o jogo pede ao console
(memória, sistema, gráficos, áudio, controle) para o que o PC entende. É um fork do
[VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) focado num ponto: **funcionar de forma estável em PCs
comuns**, com placa de 8 GB e 16 GB de RAM, onde a versão original fecha em minutos.

<table>
<tr>
<td align="center" width="25%">🧠<br><b>Orçamento de VRAM ativo</b><br><sub>a placa nunca transborda para a RAM</sub></td>
<td align="center" width="25%">🖼️<br><b>Sem texturas pretas</b><br><sub>mips menores em vez de buracos</sub></td>
<td align="center" width="25%">🛡️<br><b>Proteção de memória</b><br><sub>liberação segura antes de faltar</sub></td>
<td align="center" width="25%">🚀<br><b>Launcher inteligente</b><br><sub>detecta o PC e configura sozinho</sub></td>
</tr>
</table>

---

## 🏗️ Arquitetura

O jogo é um executável x64 nativo, então **o processador do PC roda o código do jogo diretamente**: não há emulação de
CPU. O trabalho está em tudo o que o jogo espera do console: o sistema operacional, a memória unificada, a API gráfica
do console e os shaders compilados para a GPU dele.

```mermaid
flowchart LR
    subgraph JOGO["🎮 Jogo (executável Xbox Series)"]
        CODE["Código x64 do jogo"]
    end

    subgraph ALPHA["⚙️ Project Alpha"]
        direction TB
        LOADER["<b>Loader</b><br/>mapeia o executável,<br/>resolve importações,<br/>threads e TLS"]
        HLE["<b>HLE</b><br/>sistema do console:<br/>memória, arquivos, saves,<br/>controle, áudio, rede"]
        GPU["<b>Camada gráfica</b><br/>API do console → Direct3D 12"]
        SHADER["<b>Tradutor de shaders</b><br/>ISA da GPU do console → DXIL"]
        GUARD["<b>Guarda de memória</b><br/>orçamento de VRAM,<br/>mips, liberação"]
    end

    subgraph PC["🖥️ PC"]
        CPU["CPU x64"]
        D3D["Direct3D 12 + driver NVIDIA"]
        DLSS["DLSS (Streamline)"]
    end

    CODE -- roda direto --> CPU
    CODE -- chamadas de sistema --> HLE
    CODE -- comandos gráficos --> GPU
    LOADER --> CODE
    GPU --> SHADER
    GPU <--> GUARD
    SHADER --> D3D
    GPU --> D3D
    GPU --> DLSS
```

### As peças, uma a uma

| Módulo | Pasta | O que faz |
|---|---|---|
| 📦 **PE** | `crates/victory-pe` | Lê o executável do console (formato PE) e as tabelas de importação. |
| 🚚 **Loader** | `crates/victory-loader` | Mapeia o jogo na memória, liga cada função importada à implementação certa, cria as threads e o TLS, e trata as poucas instruções que o console tem e o PC não. |
| 🧩 **HLE** | `crates/victory-hle` | *High-Level Emulation*: reimplementa as APIs do sistema do console e do GDK (`XGameRuntime`, memória `XMem`, arquivos, saves, controle `GameInput`, áudio, rede) usando as do Windows. |
| 🎨 **GPU** | `crates/victory-gpu` | Traduz a API gráfica do console (Direct3D 12.X, `d3d12_xs.dll`) para o Direct3D 12 do PC: recursos, descritores, listas de comandos, envio, texturas, upscaling e a guarda de memória do Project Alpha. |
| 🔤 **Shaders** | `crates/victory-shader` | Converte os shaders já compilados para a GPU do console (ISA RDNA, *wave64*) em DXIL para a GPU do PC (*wave32* na NVIDIA). |
| 🗃️ **Pipelines** | `crates/victory-pipeline` | Cache de shaders traduzidos e biblioteca de pipelines, para não recompilar a cada partida. |
| 🎞️ **Formatos** | `crates/victory-formats` | Texturas do console (tiling, compressão) e áudio XMA. |
| ⚙️ **Núcleo** | `crates/victory-core` | Configuração, slots de save, logs e políticas. |
| ▶️ **App** | `apps/victory` | O executável `victory.exe`: prepara, mapeia e roda o jogo. |

### O caminho de um frame

```mermaid
sequenceDiagram
    autonumber
    participant J as 🎮 Jogo
    participant G as 🎨 Camada gráfica
    participant M as 🧠 Guarda de memória
    participant S as 🔤 Shaders
    participant D as 🖥️ D3D12 / GPU

    J->>G: grava listas de comandos (API do console)
    G->>S: shader novo? traduz para DXIL (uma vez, fica no cache)
    S-->>G: pipeline pronta (biblioteca de pipelines)
    G->>M: preciso de memória na placa para texturas e cópias
    M-->>G: dentro do orçamento? libera ou reduz mips
    G->>D: listas traduzidas + cópias da memória do jogo
    D-->>G: frame pronto
    G->>D: upscaling (DLSS) e Present
    G-->>J: devolve o que a GPU escreveu na memória do jogo
```

### Por que a memória é o ponto crítico

No console, CPU e GPU dividem **uma única memória**. No PC elas são **duas**: a RAM e a VRAM. A camada mantém cópias da
memória do jogo na placa e sincroniza as duas a cada frame. Numa placa de 8 GB isso aperta: quando a VRAM passa do
orçamento, o Windows joga o excesso na **memória compartilhada**, que é **RAM travada**. Com 16 GB, ela acaba e o jogo
cai.

```mermaid
flowchart LR
    A["Texturas + cópias<br/>+ render targets"] --> B{"VRAM dentro<br/>do orçamento?"}
    B -- sim --> OK["✅ tudo na placa<br/>frames estáveis"]
    B -- não --> C["Windows move o excesso<br/>para a RAM compartilhada"]
    C --> D["RAM travada cresce"]
    D --> E["💥 GPU trava ou<br/>falta memória"]
    B -. "Project Alpha" .-> F["🧠 reduz mips,<br/>devolve blocos,<br/>libera o ocioso"]
    F --> OK
```

---

## 🧠 O que o Project Alpha muda

### O orçamento de VRAM ativo

A cada segundo, a guarda lê o uso real da placa e reage, com histerese para não ficar oscilando:

```mermaid
stateDiagram-v2
    direction LR
    [*] --> Folga
    Folga --> Apertado: uso acima de 90% do limite
    Apertado --> Estourado: no limite ou RAM compartilhada acima de 80%
    Estourado --> Apertado: uso abaixo de 97%
    Apertado --> Folga: uso abaixo de 85%
    Folga: Folga - texturas em resolução cheia
    Apertado: Apertado - novas texturas 1 mip menor
    Estourado: Estourado - 2 mips menores, nada cresce, blocos ociosos devolvidos
```

### Todas as mudanças

<details open>
<summary><b>🧠 Memória de vídeo</b></summary>

| Mudança | Switch (padrão) |
|---|---|
| Orçamento de VRAM ativo (`QueryVideoMemoryInfo` + aviso de mudança de orçamento) | `VICTORY_VRAM_BUDGET` (ligado) |
| Mips menores em vez de texturas pretas (automático: 0, 1 ou 2; ou fixo) | `VICTORY_TEXTURE_MIP_DROP` (automático) |
| Toda textura com pelo menos o mip pequeno | `VICTORY_TILES_TAIL_ALWAYS` (ligado) |
| Blocos de textura quase vazios esvaziados e devolvidos | `VICTORY_POOL_DRAIN` (ligado) |
| Prioridade de residência; blocos vazios saem da VRAM quando estoura | `VICTORY_RESIDENCY_PRIORITY` (**experimental**) |
| Reserva de render targets proporcional ao perfil Series S (1.536 MB) | `VICTORY_CARD_ROOM_FOR_TARGETS_MB` |
| Cópias da memória do jogo na VRAM via ReBAR em PCs com até 20 GB de RAM | `VICTORY_WINDOWS_BAR_MB` (1024 nesses PCs) |

</details>

<details open>
<summary><b>🛡️ Estabilidade e RAM</b></summary>

| Mudança | Switch (padrão) |
|---|---|
| Liberação de memória ociosa quando a RAM aperta, só depois de a GPU terminar de usar | `VICTORY_EMERGENCY_RECLAIM` (ligado) |
| Mínimo garantido conforme a demanda e espaçamento crescente (1 s → 30 s) | `VICTORY_RECLAIM_BACKOFF` (ligado) |
| Novas tentativas ao criar e fechar listas de comandos sem memória | `VICTORY_PRELUDE_RETRY` (ligado) |
| Pipelines compiladas uma por vez quando a RAM está no limite (protege o driver) | `VICTORY_PIPELINE_RAM_GATE` (ligado) |

</details>

<details>
<summary><b>🎨 Imagem e desempenho</b></summary>

| Mudança | Switch (padrão) |
|---|---|
| Raios "erram" quando as estruturas de ray tracing não são construídas (sem granulado) | `VICTORY_RT_MISS` (ligado) |
| Biblioteca de pipelines própria desta versão (sem recompilar a cada partida) | `VICTORY_LIBRARY_OWN` (ligado) |

</details>

<details>
<summary><b>🧪 Ferramentas de teste</b></summary>

| Mudança | Switch (padrão) |
|---|---|
| Fast boot: entra no mundo sozinho, para testes repetíveis | `VICTORY_FAST_BOOT` (desligado) |
| Slots de save separados para testes | `VICTORY_SAVE_SLOT` (desligado) |
| Registro de cada frame (`frames.csv`) e capturas de tela | `VICTORY_CAPTURE_LOG` (desligado) |

</details>

### 📊 Resultados medidos

> RTX 4060 8 GB · 16 GB DDR5 · i5-14600KF · perfil Series S · DLSS Desempenho · sem geração de frames · sem ray tracing

| | Original | Project Alpha |
|---|:---:|:---:|
| fps no mundo | ~13–17 (VRAM estourada) | **26–28** |
| Cutscenes | instáveis | **30 fps** (o teto do jogo) |
| VRAM | ~0,9 GB acima do orçamento | **no limite** |
| Tempo até fechar | minutos | em verificação (ver abaixo) |

> [!NOTE]
> As builds `f728a52`–`92c2e25` podiam fechar com `0x887A0001` depois de alguns minutos. Uma bisseção automática
> encontrou a causa (o limite de texturas por frame, `f728a52`), já revertida em `18b0aab`. A nova verificação em
> jogo está em andamento.

---

## 🎮 Como jogar

### Requisitos

| | Mínimo | Recomendado |
|---|---|---|
| Sistema | Windows 10 64 bits | Windows 11 |
| GPU | NVIDIA RTX, 8 GB | RTX 40/50, 12 GB ou mais |
| RAM | 16 GB | **32 GB** (libera geração de frames e ray tracing) |
| Paginação | 16 GB | 32 GB ou mais, em SSD |
| Outros | HAGS ligado para geração de frames · sua própria cópia do jogo · [Rust](https://rustup.rs) e Visual Studio Build Tools para compilar | |

### Passo a passo

```powershell
# 1. Compile uma vez
cargo build --release -p victory --locked

# 2. Baixe os arquivos do DLSS (da própria NVIDIA)
.\Get-NVIDIA-DLSS.cmd

# 3. Compile e abra o launcher (ou baixe o ProjectAlpha.exe pronto em Releases)
cargo build --release --manifest-path launcher\Cargo.toml
.\launcher	arget
elease\ProjectAlpha.exe
```

> [!TIP]
> O Agility SDK (`D3D12\D3D12Core.dll`) precisa estar ao lado do `victory.exe`. Veja
> [como obtê-lo no VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA).

---

## 🚀 Launcher

O launcher detecta o seu PC e escolhe as configurações, sempre explicando o motivo de cada uma.

```mermaid
flowchart LR
    A["🔍 Detecta<br/>GPU · VRAM · RAM<br/>CPU · HAGS · ReBAR"] --> B["🧮 Regras<br/>do Project Alpha"]
    B --> C["⚙️ Configuração<br/>perfil · DLSS · FG<br/>RT · mips"]
    C --> D["✅ Verifica<br/>arquivos · RAM livre<br/>apps pesados"]
    D --> E["▶️ Joga"]
    E --> F["📋 Explica<br/>por que fechou"]
```

| Seu PC | O launcher escolhe |
|---|---|
| VRAM ≤ 10 GB **ou** RAM ≤ 24 GB | perfil **Series S** |
| RTX com 8 GB · 12 GB · mais | DLSS **Desempenho** · **Equilibrado** · **Qualidade** |
| RTX 40/50 + HAGS + RAM ≥ 32 GB + VRAM ≥ 12 GB | geração de frames disponível |
| VRAM ≥ 16 GB + RAM ≥ 32 GB | ray tracing disponível |
| VRAM ≤ 8 GB com RAM ≤ 16 GB | 1 mip a menos, fixo |
| VRAM ≤ 6 GB | 2 mips a menos |

Tudo pode ser alterado à mão, e **Restaurar recomendado** volta às escolhas automáticas. No jogo, o menu **F1** salva as
mudanças e **SAVE AND RESTART NOW** reabre pelo launcher.

---

## 🩺 Solução de problemas

| Mensagem | Causa provável | O que fazer |
|---|---|---|
| **Falta de RAM** (`0x8007000E`) | RAM acabou | feche navegador e Discord; use Series S; desligue geração de frames e ray tracing |
| **GPU travou** (`0x887A0006`) | VRAM estourou | Series S; mips no automático ou em 1; ray tracing desligado |
| **Erro de comando da GPU** (`0x887A0001` / `0x887A0005`) | comando inválido | atualize para o `main` mais recente; se continuar, envie os logs no Discord |
| **Fechado / perdeu o foco** | a janela perdeu o foco | evite Alt+Tab e clicar fora da janela |
| Objetos faltando no começo | primeira compilação de pipelines | melhora a partir da segunda partida |

Os logs ficam em `%LOCALAPPDATA%\victory\logs\`. Ao pedir ajuda, envie o `play-vn-<data>.err.log` e o
`switches.txt` da mesma sessão.

---

## 🤝 Comunidade

<p align="center">
  <a href="https://discord.gg/YhvqMpd7d"><img src="launcher/assets/resource_480.png" alt="Project Alpha" width="260"></a><br>
  <b><a href="https://discord.gg/YhvqMpd7d">Entre no Discord do Project Alpha</a></b><br>
  <sub>dúvidas · testes · novidades</sub>
</p>

## 🙏 Créditos

- **Base:** [trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) e todos os que ele credita.
- **Código e ideias portados**, com crédito em cada commit:
  - [ZigZagBoi1/ScarlettPort](https://github.com/ZigZagBoi1/ScarlettPort): fast boot, ferramentas de teste, pool e novas tentativas de prelúdios.
  - [crossducking/RAZDA4A-XEN](https://github.com/crossducking/RAZDA4A-XEN): liberação de memória de emergência.
  - [readmet3xt-lab/foxhound](https://github.com/readmet3xt-lab/foxhound): reserva de render targets no Series S, margem real do orçamento de VRAM (`VICTORY_ROOM_REAL`), envio de texturas sem planos repetidos (`VICTORY_PLANE_SAME`) e esperas de escrita sem `VirtualQuery` (`VICTORY_FAULT_ASK`), pelo upstream.
  - [ToLIManl/VIctory-Hydra](https://github.com/ToLIManl/VIctory-Hydra): as configurações do próprio motor do jogo (sombras, distância de detalhe, objetos pequenos, volumétrico) e o núcleo de alterações conferidas byte a byte.
  - [Op-lite/victory-scarlett](https://github.com/Op-lite/victory-scarlett) (fork para placas de 8 GB): redução de mips, devolução de blocos e `RT_MISS`.
  - [fxceless/victory-fork](https://github.com/fxceless/victory-fork) e [Marvisak/VIctory](https://github.com/Marvisak/VIctory).

## 📄 Licença

GPL-3.0-or-later, como o projeto original. Projeto independente, sem afiliação com nenhuma desenvolvedora, publicadora ou
fabricante de hardware.
