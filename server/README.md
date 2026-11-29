# Servidor de recomendações do Project Alpha

Um servidor pequeno que o launcher (ProjectAlpha.exe) consulta para receber **configurações
recomendadas pelo Claude**. A chave da API da Anthropic fica **só neste servidor**: nunca no
launcher, nunca no repositório.

- `POST /v1/recommend`: recebe o hardware, as configurações atuais e as últimas sessões; devolve
  as configurações recomendadas e o motivo de cada uma.
- `GET /v1/health`: `{"ok": true, "model": "...", "configured": true, "budget_left_usd": 4.97, "features": ["experiment"]}`
  (`features`: o que `POST /v1/sessions` aceita além do primeiro formato; o launcher lê isto antes de mandar `experiment`).
  `"configured": false` = falta `ANTHROPIC_API_KEY`; o `/v1/recommend` responde `502 not_configured`.
- `POST /v1/sessions`: o relatório de uma sessão de jogo (só se o jogador ativar no launcher).
- `DELETE /v1/sessions/mine`: apaga todos os relatórios de uma instalação ("apagar meus dados").
- `GET /v1/insights`: as combinações mais estáveis por classe de VRAM/RAM (só agregados).
- `GET /admin`: o painel com as análises (protegido por `ADMIN_TOKEN`).

Se o servidor recusar ou falhar (limite, orçamento, erro), o launcher usa as próprias regras
(`launcher/src/rules.rs`). O servidor é só um "palpite melhor"; nada depende dele.

Roda em qualquer Linux com Docker (Fedora, RHEL/Rocky/Alma, Arch, openSUSE, Alpine...): a API
(Python/FastAPI) atrás do Caddy, que tira e renova o certificado HTTPS sozinho.

---

## Passo a passo (VPS Linux qualquer)

### 1. O que você precisa

- Um VPS com Linux (1 vCPU e 512 MB de RAM bastam), com acesso `root` ou `sudo`.
- Um domínio (ou subdomínio, ex.: `alpha.seudominio.com`).
- Uma chave da API da Anthropic (<https://console.anthropic.com>, em *API Keys*).

### 2. Apontar o DNS

No painel do seu domínio, crie um registro **A** com o nome escolhido (ex.: `alpha`) apontando
para o **IP público do VPS**. Se o VPS tiver IPv6, crie também um **AAAA**.

Confira (pode levar alguns minutos):

```sh
dig +short alpha.seudominio.com      # ou: nslookup alpha.seudominio.com
```

Tem que aparecer o IP do VPS. O Caddy só consegue o certificado depois disso.

### 3. Instalar o Docker e o plugin Compose

Escolha a linha da sua distribuição:

```sh
# Fedora, RHEL, CentOS Stream, Rocky, Alma, SLES (script oficial da Docker):
curl -fsSL https://get.docker.com | sudo sh

# Arch / Manjaro:
sudo pacman -S --needed docker docker-compose

# openSUSE:
sudo zypper install docker docker-compose

# Alpine:
sudo apk add docker docker-cli-compose
```

Ligue o serviço:

```sh
sudo systemctl enable --now docker        # Alpine: sudo rc-update add docker && sudo service docker start
docker compose version                    # tem que mostrar "Docker Compose version v2..."
```

(Opcional: `sudo usermod -aG docker $USER` e entre de novo para usar `docker` sem `sudo`.)

### 4. Abrir as portas 80 e 443

O Caddy precisa da 80 (validação do certificado) e da 443 (HTTPS; a 443/UDP é o HTTP/3, opcional).

```sh
# firewalld (Fedora, RHEL, Rocky, Alma, openSUSE):
sudo firewall-cmd --permanent --add-service=http --add-service=https
sudo firewall-cmd --permanent --add-port=443/udp
sudo firewall-cmd --reload

# ufw:
sudo ufw allow 80/tcp && sudo ufw allow 443/tcp && sudo ufw allow 443/udp
```

Se o provedor do VPS tem um firewall no painel (Hetzner, Oracle, AWS, etc.), libere as mesmas
portas lá também. Não abra a porta 8000: a API só é acessível pelo Caddy, na rede interna do Docker.

### 5. Baixar o código

```sh
git clone <url-do-repositorio> VN-work
cd VN-work
git checkout scarlett-work
cd server
```

O `docker-compose.yml` monta `../launcher/assets` (somente leitura) para ler o catálogo de
switches `switches.json`. Se o arquivo não existir, o servidor funciona normalmente, só não sugere
switches. Para usar outra pasta, defina `CATALOG_DIR=/caminho/da/pasta` no `.env`.

### 6. Configurar

```sh
cp .env.example .env
chmod 600 .env
nano .env          # ou vi
```

Preencha pelo menos:

```ini
ANTHROPIC_API_KEY=sk-ant-...
DOMAIN=alpha.seudominio.com
```

O resto já vem com valores seguros (modelo `claude-opus-5-5`, US$ 5 por dia, 20 pedidos por dia por
instalação, 20 por IP). O `.env` está no `.gitignore` e nunca vai para o git.

### 7. Subir

```sh
docker compose up -d --build
```

Na primeira vez o Caddy pede o certificado (alguns segundos).

### 8. Testar

```sh
curl https://alpha.seudominio.com/v1/health
# {"ok":true,"model":"claude-opus-5-5","configured":true,"budget_left_usd":5.0}
# "configured":false: a ANTHROPIC_API_KEY não chegou ao contêiner (veja o .env / as variáveis).
```

Um pedido completo (gasta uma chamada à API, poucos centavos):

```sh
curl -sS https://alpha.seudominio.com/v1/recommend \
  -H 'Content-Type: application/json' \
  -H 'X-Project-Alpha: 0.1.0' \
  -d '{
    "install_id": "6f1c1f7e-3a7e-4c55-9d1b-2b8f3c0e9a10",
    "launcher_version": "0.1.0",
    "lang": "pt-BR",
    "hardware": {
      "gpu": {"name": "NVIDIA GeForce RTX 4060", "vendor": "NVIDIA", "vram_gb": 8, "rtx_generation": 40, "driver": "581.29"},
      "ram_gb": 15.8, "pagefile_gb": 20,
      "cpu": {"name": "Intel Core i5-14600KF", "cores": 14, "logical": 20, "avx2": true},
      "windows_build": "22631.4460", "hags": true, "rebar": "on"
    },
    "current": {"console": "series-x", "dlss": "quality", "framegen": "2", "ray_tracing": false,
                "mip_drop": "auto", "residency": "off", "keyboard_mouse": false, "overrides": {}},
    "history": [{"date": "28/11/2026 17:30", "duration_s": 300, "exit_reason": "gpu_hung", "avg_fps": 18.5}]
  }'
```

### 9. Ver os logs

```sh
docker compose logs -f api      # pedidos (sem conteúdo), custo de cada chamada, erros
docker compose logs -f caddy    # certificado HTTPS
docker compose ps               # estado (a API tem healthcheck)
```

### 10. Atualizar

```sh
cd VN-work && git pull && cd server
docker compose up -d --build
```

### 11. Backup

Tudo o que importa está no volume `projectalpha_api-data` (o arquivo SQLite com contadores, gasto
diário e cache). Perder isso não é grave: os limites do dia e o cache recomeçam do zero.

```sh
docker compose stop api
docker run --rm -v projectalpha_api-data:/data -v "$PWD":/backup alpine \
  tar czf /backup/api-data-$(date +%F).tgz -C /data .
docker compose start api
```

Restaurar: `docker compose stop api`, depois o mesmo `docker run` com
`sh -c 'rm -rf /data/* && tar xzf /backup/api-data-AAAA-MM-DD.tgz -C /data'`, e `docker compose start api`.

Os certificados ficam em `projectalpha_caddy-data` (o Caddy pede de novo se sumirem; não precisa de backup).

### 12. Mudar orçamento, limites ou modelo

Edite o `.env` e recrie a API:

```sh
nano .env                       # DAILY_BUDGET_USD=10, MODEL=claude-sonnet-5-5, LIMIT_PER_INSTALL=10...
docker compose up -d            # recria o container com os novos valores
```

| Variável | Padrão | O que faz |
|---|---|---|
| `MODEL` | `claude-opus-5-5` | `claude-opus-5-5`, `claude-sonnet-5-5` ou `claude-haiku-5-5` (outro valor: o servidor não sobe) |
| `DAILY_BUDGET_USD` | `5` | gasto máximo por dia (UTC); passou: `503 {"error":"budget"}` |
| `LIMIT_PER_INSTALL` / `LIMIT_PER_IP` | `20` / `20` | pedidos por dia (UTC); respostas do cache não contam |
| `FALLBACKS` | `default` | fallback da Anthropic quando o modelo recusa (`off` desliga; o Haiku não tem) |
| `CACHE_TTL_DAYS` | `7` | validade das respostas guardadas |
| `REQUIRE_CLIENT_HEADER` / `ALLOWED_BUILDS` | `1` / vazio | exige `X-Project-Alpha`; opcionalmente só estes builds |
| `CATALOG_DIR` | `../launcher/assets` | pasta com o `switches.json` |

Preço por milhão de tokens (entrada / saída): Opus 5.5 US$ 4 / 20, Sonnet 5.5 US$ 2 / 10, Haiku 5.5
US$ 0,10 / 0,50. Uma recomendação típica com o Opus custa alguns centavos (o prompt do sistema fica
em cache na Anthropic e sai bem mais barato a partir do segundo pedido em 5 minutos).

---

## Que dados ficam guardados

- **IP**: só um hash SHA-256 com um "sal" aleatório que é **trocado todo dia** (o sal antigo é
  apagado, então os hashes de ontem não identificam ninguém). Usado só para o limite por IP.
- **install_id** (um UUID aleatório que o launcher cria uma vez): também só como hash com o mesmo
  sal diário. Usado só para o limite por instalação.
- **Gasto do dia**: um total em dólares por dia (sem dado pessoal), guardado por 90 dias.
- **Cache**: a chave é o hash do hardware normalizado + configurações + motivos de saída; o valor é
  a resposta. O hardware em si **não** é guardado. Cada entrada vale 7 dias.
- **Logs**: nível info, sem o corpo dos pedidos nem das respostas. O Caddy não grava log de acesso.
- O launcher **não** envia nome de usuário, caminhos de pastas nem nada pessoal; o servidor
  rejeita (422) qualquer campo que pareça um caminho (`C:\...`, `/home/...`, `%USERPROFILE%`...).
- Para a Anthropic vão o hardware, as configurações e o histórico (sem o install_id).

## Proteções (o endpoint é público)

- Limite por instalação e por IP (SQLite), orçamento diário, cache de 7 dias.
- Corpo de no máximo 64 KB (no Caddy e na API), validação estrita (campo a mais = 422).
- O IP do cliente vem do `X-Forwarded-For` **só quando o pedido chega do Caddy** (que escreve o
  cabeçalho por cima do que o cliente mandou).
- Cabeçalho `X-Project-Alpha: <build do launcher>`: não é segredo (qualquer segredo dentro do
  launcher seria extraível), só filtra tráfego aleatório.
- Sem CORS, sem páginas de documentação, tempo máximo de 120 s por pedido.
- O prompt do sistema fica no servidor; o cliente não consegue mudá-lo.

---

## Contrato com o launcher

### Pedido: `POST /v1/recommend`

Cabeçalhos: `Content-Type: application/json`, `X-Project-Alpha: <build do launcher>`.

```json
{
  "install_id": "6f1c1f7e-3a7e-4c55-9d1b-2b8f3c0e9a10",
  "launcher_version": "0.1.0",
  "lang": "pt-BR",
  "hardware": {
    "gpu": {"name": "NVIDIA GeForce RTX 4060", "vendor": "NVIDIA", "vram_gb": 8.0, "rtx_generation": 40, "driver": "581.29"},
    "ram_gb": 15.8,
    "pagefile_gb": 20.0,
    "cpu": {"name": "Intel(R) Core(TM) i5-14600KF", "cores": 14, "logical": 20, "avx2": true},
    "windows_build": "22631.4460",
    "hags": true,
    "rebar": "ligado"
  },
  "current": {
    "console": "series-s",
    "dlss": "performance",
    "framegen": "0",
    "ray_tracing": false,
    "mip_drop": "1",
    "residency": "off",
    "keyboard_mouse": false,
    "overrides": {"VICTORY_THIN": "1"}
  },
  "history": [
    {"date": "28/11/2026 17:30", "duration_s": 1380, "exit_reason": "closed", "exit_text": "A janela do jogo foi fechada.", "avg_fps": 21.4, "budget_line": "VRAM 7.1/8 GB"}
  ]
}
```

| Campo | Valores |
|---|---|
| `install_id` | UUID |
| `launcher_version` | até 32 caracteres `[0-9A-Za-z.+_-]` |
| `lang` | `"pt-BR"` (padrão) ou `"en"`: idioma de `summary` / `reasons` / `warnings` |
| `hardware.gpu.vram_gb`, `ram_gb`, `pagefile_gb` | número (`hw.rs`: `vram_gb`, `ram.total_gb`, `pagefile.total_gb`) |
| `hardware.gpu.rtx_generation` | 0, 20, 30, 40, 50 (`hw.rs`) |
| `hardware.cpu.avx2` | `true`, `false` ou `null` |
| `hardware.windows_build` | ex.: `"22631.4460"` |
| `hardware.rebar` | `"on"`/`"off"`/`"unknown"` ou os do `hw.rs`: `"ligado"`/`"desligado"`/`"desconhecido"` |
| `current.console` | `"series-s"`, `"series-x"` |
| `current.dlss` | `"off"`, `"dlaa"`, `"quality"`, `"balanced"`, `"performance"` |
| `current.framegen` | `"0"`, `"2"`, `"3"`, `"4"`, `"5"`, `"6"` |
| `current.mip_drop` | `"auto"`, `"0"`, `"1"`, `"2"`, `"3"` |
| `current.residency` | `"off"` = `residency_off: true` do launcher (`VICTORY_RESIDENCY_PRIORITY=0`); `"on"` = `residency_off: false` |
| `current.keyboard_mouse` | `mnk` do launcher |
| `current.overrides` | até 200 pares `VICTORY_*` → texto (≤ 200 caracteres, **sem caminhos**: não envie `VICTORY_MNK_BINDINGS`, `VICTORY_STREAMLINE_DIR`, `VICTORY_GAME_DIR`, `VICTORY_*_DIR`, `VICTORY_MENU_FILE/PLAY`) |
| `history` | até 5 itens; `exit_reason` = `ExitReason.kind` (`crash`, `gpu_hung`, `out_of_ram`, `gpu_command`, `menu_restart`, `closed`, `suspended`, `unknown`); `exit_text` ≤ 200 (o `title`/`detail`, sem a linha do log se ela tiver caminho); `avg_fps` número ou `null`; `budget_line` ≤ 300; `date` `dd/MM/yyyy HH:mm` ou ISO 8601 |

Campos a mais, tipos errados (ex.: `"8"` em vez de `8`) ou texto com caminho: `422`.

### Resposta `200`

```json
{
  "summary": "Seu PC está no limite de memória: use a configuração estável de 8 GB / 16 GB.",
  "settings": {
    "console": "series-s",
    "dlss": "performance",
    "framegen": "0",
    "ray_tracing": false,
    "mip_drop": "1",
    "residency": "off",
    "keyboard_mouse": false
  },
  "reasons": {
    "console": "VRAM 8 GB / RAM 16 GB: o Series X esgotou a memória nos testes.",
    "dlss": "RTX 40 com 8 GB: Desempenho economiza VRAM.",
    "framegen": "Desligada: RAM 16 GB (< 32) e VRAM 8 GB (< 12).",
    "ray_tracing": "Precisa VRAM ≥ 16 GB e RAM ≥ 32 GB.",
    "mip_drop": "1 nível a menos ajuda placas de 8 GB.",
    "residency": "Despejo por prioridade ainda é experimental.",
    "keyboard_mouse": "Mantido como está."
  },
  "switches": [
    {"name": "VICTORY_ALLOCATOR_TRIM", "value": "1", "reason": "Devolve memória ao Windows."}
  ],
  "warnings": ["A última sessão terminou em gpu_hung: feche o navegador antes de jogar."],
  "model": "claude-opus-5-5",
  "cached": false
}
```

O servidor confere a resposta do modelo antes de devolver: valores fora das listas acima viram o
valor atual (com um motivo dizendo isso), switches fora do catálogo (ou com valor fora da lista do
catálogo, ou com caminho) são descartados, e os textos são cortados (resumo ≤ 1000, motivos ≤ 500,
no máximo 20 switches e 10 avisos). `model` é o modelo que respondeu (pode ser o de fallback);
`cached: true` quando veio do cache (sem chamada à API).

### Erros (o launcher deve cair nas regras dele em qualquer um)

| Código | Corpo | Quando |
|---|---|---|
| 403 | `{"error":"client"}` | sem `X-Project-Alpha` (ou build fora de `ALLOWED_BUILDS`) |
| 413 | `{"error":"too_large","limit_bytes":65536}` | corpo > 64 KB |
| 422 | `{"error":"invalid","detail":[{"loc":"...","msg":"..."}]}` | validação |
| 422 | `{"error":"refused"}` | o modelo (e o fallback) recusou |
| 429 | `{"error":"rate_limit","scope":"install"\|"ip"}` + `Retry-After` | limite diário |
| 502 | `{"error":"max_tokens"}`, `{"error":"bad_output"}`, `{"error":"upstream","status":500}`, `{"error":"upstream_unreachable"}` | falha do modelo / da API |
| 503 | `{"error":"budget"}` + `Retry-After` | orçamento do dia esgotado |
| 503 | `{"error":"upstream_rate_limited"}` + `Retry-After` | a API da Anthropic pediu para esperar |
| 504 | `{"error":"timeout"}` | passou de 120 s |

O catálogo `switches.json` pode ser uma lista de nomes, uma lista de objetos
`{"name": "VICTORY_...", "description": "...", "values": ["0","1"], "default": "1"}`, um objeto
`{"switches": [...]}` ou um mapa `{"VICTORY_...": "descrição" | {...}}`. É relido quando o arquivo muda.

---

## Relatórios de sessão e painel

O launcher pode (se o jogador ativar) mandar um relatório de cada sessão: hardware, configurações,
duração, motivo de saída, fps, linhas de orçamento de memória e o log (já sem caminhos e dados
pessoais). O painel `/admin` cruza tudo para mostrar quais configurações são mais estáveis em cada
faixa de hardware e se algum build piorou.

### Ligar o painel no Easypanel

1. Gere um token (no seu PC ou no servidor):

   ```sh
   openssl rand -hex 32
   ```

2. No Easypanel, abra o serviço da API → **Environment** → adicione `ADMIN_TOKEN=<o token>` →
   **Save** → **Deploy** (o serviço reinicia com a variável).
3. Abra `https://<seu-domínio>/admin`, cole o token no formulário e entre. O navegador guarda um
   cookie de sessão (HttpOnly, Secure, SameSite=Strict, vale 12 h); o token nunca vai na URL.
4. Para sair: botão **Sair** no topo. Para trocar o token: mude `ADMIN_TOKEN` e faça deploy (todas
   as sessões abertas caem).

Sem `ADMIN_TOKEN`, todas as rotas `/admin` respondem 404. Tentativas erradas são limitadas
(5 por IP e 50 no total a cada 15 minutos). Também dá para usar `Authorization: Bearer <token>`
(ex.: `curl -H "Authorization: Bearer $TOKEN" https://<domínio>/admin/export.csv -o sessoes.csv`).

Fora do Easypanel (Docker Compose): ponha `ADMIN_TOKEN=` no `.env` e rode `docker compose up -d`.

O volume `/data` guarda tudo: `projectalpha.sqlite3` (limites, gasto, cache), `sessions.sqlite3`
(relatórios e logs) e `sessions.salt` (o sal secreto dos hashes de instalação; **faça backup junto**:
sem ele as sessões novas de uma instalação não se juntam às antigas).

### O que o painel mostra

- Totais (sessões, instalações, horas, taxa de crash, fps e duração medianos) e sessões por dia.
- Taxa de crash e fps mediano por GPU, por classe de VRAM (≤6, 8, 10–12, 16, 20+ GB) e de RAM
  (8, 16, 32+ GB). "Crash" = sessão que terminou em `crash`, `gpu_hung`, `out_of_ram` ou `gpu_command`.
- A matriz de combinações (console × DLSS × geração de quadros × mip drop) por classe de VRAM/RAM,
  com sessões, duração mediana, taxa de crash e fps mediano. A **mais estável** de cada classe (verde)
  é a de menor limite superior de crash (intervalo de Wilson de 95%: poucas sessões contam como mais
  arriscadas), depois a de maior duração; só entra quem tem pelo menos `ADMIN_MIN_COMBO` sessões.
- Motivos de saída e códigos `device_removed` mais comuns.
- Comparação por versão do launcher e commit do runtime (⚠ quando a taxa de crash está bem acima da
  média do período): para ver se um build regrediu.
- Filtros por período, fabricante da GPU, classe de VRAM/RAM, versão e commit; lista das últimas 100
  sessões com detalhes e download do log (`.txt`).
- **Experimentos A/B** (`/admin/experiments`): sessões marcadas com uma tag de experimento (o
  `--experiment <tag>` do launcher, ex.: as rodadas de `scripts/effects-ab.ps1` com efeitos
  desligados de propósito). Ficam **fora** dos números do painel (há a caixa "incluir experimentos"),
  de `/v1/insights` e dos dados da comunidade no prompt da recomendação. A página agrupa as tags pelo
  prefixo (`fx-`) e mostra, por tag: sessões, fps mediano e p5 (das médias das sessões), Δ da mediana
  contra uma referência (padrão `fx-base`, escolhível), 1% low mediano, taxa de crash e o limite
  superior de Wilson (95%), duração mediana, pico de VRAM mediano, runtimes e links para as sessões;
  `GET /admin/experiments.csv` exporta as sessões com a coluna da tag.

### Exportar

**Exportar CSV** no topo do painel (respeita os filtros, inclusive "incluir experimentos") ou
`GET /admin/export.csv`: uma linha por sessão, sem os logs, com o hash curto da instalação e a coluna
`experiment`. Os experimentos: `GET /admin/experiments.csv`.

### O que fica guardado e por quanto tempo

- Por sessão: hardware (GPU, VRAM, RAM, CPU, build do Windows, HAGS, ReBAR), configurações e
  switches, controle, horário de início, duração, motivo e código de saída, fps, frames, orçamento e
  pico de VRAM, RAM livre mínima, linhas de orçamento, código `device_removed`, versão do launcher,
  commit do runtime e o log (comprimido).
- A instalação só como hash SHA-256 com um sal secreto (`/data/sessions.salt`): agrupa as sessões
  de uma instalação sem guardar o ID dela.
- **Nenhum IP** nos relatórios (o limite diário usa um hash de IP com sal trocado todo dia, que some
  no dia seguinte).
- Cada relatório é apagado automaticamente depois de `RETENTION_DAYS` (padrão 90 dias).
- O servidor recusa (422) relatórios com caminhos de usuário ou de unidade (`C:\`, `\Users\`,
  `/Users/`, `/home/...`, `\\servidor\`) ou e-mails: se aparecer, é um erro no filtro do launcher.

### LGPD

- **Opt-in**: o launcher só manda relatórios se o jogador ativar.
- **Pseudônimo**: nenhum nome, e-mail, caminho ou IP; a instalação vira um hash com sal secreto.
- **Retenção**: 90 dias por padrão (`RETENTION_DAYS`).
- **Eliminação a pedido**: o launcher chama `DELETE /v1/sessions/mine` com o `install_id` (botão
  "apagar meus dados") e tudo daquela instalação é apagado na hora. Se alguém pedir por e-mail, peça
  o `install_id` (aparece no launcher) e rode o mesmo pedido:

  ```sh
  curl -X DELETE https://<domínio>/v1/sessions/mine -H 'Content-Type: application/json' \
    -H 'X-Project-Alpha: admin' -d '{"install_id":"<uuid>"}'
  ```

- Finalidade: melhorar as configurações recomendadas e o próprio runtime. Os dados não são vendidos
  nem compartilhados; `/v1/insights` só publica agregados (mínimo de 20 sessões por grupo).

### Contrato: `POST /v1/sessions`

Cabeçalhos: `Content-Type: application/json`, `X-Project-Alpha: <build>`, opcionalmente
`Content-Encoding: gzip` (recomendado). Limites: 1 MiB comprimido, 8 MiB descomprimido.

```json
{
  "install_id": "6f1c1f7e-3a7e-4c55-9d1b-2b8f3c0e9a10",
  "launcher_version": "0.2.0",
  "runtime_commit": "a1b2c3d",
  "lang": "pt-BR",
  "hardware": {
    "gpu": {"name": "NVIDIA GeForce RTX 4060", "vendor": "NVIDIA", "vram_gb": 8.0, "rtx_generation": 40, "driver": "581.29"},
    "ram_gb": 15.8, "pagefile_gb": 20.0,
    "cpu": {"name": "Intel(R) Core(TM) i5-14600KF", "cores": 14, "logical": 20, "avx2": true},
    "windows_build": "22631.4460", "hags": true, "rebar": "ligado"
  },
  "settings": {
    "console": "series-s", "dlss": "performance", "framegen": "0", "ray_tracing": false,
    "mip_drop": "1", "residency": "off", "keyboard_mouse": false, "controller": "xbox",
    "overrides": {"VICTORY_THIN": "1"}
  },
  "session": {
    "started_at": "2026-11-28T17:30:00Z", "duration_s": 1380, "exit_reason": "closed", "exit_code": 0,
    "avg_fps": 21.4, "min_fps": 9.8, "max_fps": 31.0, "p1_low_fps": 11.2, "frames": 29500,
    "vram_budget_mb": 7600, "vram_peak_mb": 7420, "ram_free_min_mb": 2100,
    "budget_lines": ["budget: VRAM 7.1/8 GB, shared 2.3 GB"],
    "device_removed_code": null
  },
  "log": {"lines": ["[victory] start", "frame 100: 21 fps", "window closed"], "truncated": false},
  "experiment": null
}
```

| Campo | Regras |
|---|---|
| `runtime_commit` | 1–64 caracteres `[0-9A-Za-z.+_-]` |
| `hardware` | igual ao de `/v1/recommend` |
| `settings` | os mesmos valores de `/v1/recommend` + `controller`: `xbox`, `playstation`, `generic`, `keyboard`, `none`; `overrides` até 200 `VICTORY_*` |
| `session.started_at` | ISO 8601 **com fuso** (`Z` ou `+00:00`) |
| `session.exit_reason` | `crash`, `gpu_hung`, `out_of_ram`, `gpu_command`, `menu_restart`, `closed`, `suspended`, `unknown` |
| `session.exit_code` | inteiro ou `null` (aceita o código do Windows como sem sinal, até 4294967295) |
| `avg_fps` / `min_fps` / `max_fps` / `p1_low_fps` | número ou `null` (`p1_low_fps` opcional) |
| `frames`, `*_mb` | inteiros ≥ 0 (`*_mb` podem ser `null`) |
| `budget_lines` | até 50, cada uma ≤ 300 caracteres |
| `device_removed_code` | `"0x887A0006"` (hex) ou `null`/ausente |
| `log.lines` | até 4000 linhas, cada uma ≤ 500 caracteres; tab permitido, outros caracteres de controle não (tire as cores ANSI) |
| `log.truncated` | `true` se o launcher cortou o log |
| `experiment` | opcional: tag de experimento A/B, 1–48 caracteres `[a-z0-9._-]`, ou `null`/ausente. Sem o campo, o servidor usa `settings.overrides["VICTORY_AB_TAG"]` quando é uma tag válida (launchers que falam com um servidor sem a feature `experiment` mandam só o override). Bancos antigos ganham a coluna na partida (`ALTER TABLE`) e ela é preenchida a partir dos overrides guardados. |

Respostas: `201 {"id": "9f2c4e1a7b3d5c60"}`; `403 client`; `413 too_large`; `415 content_type` /
`content_encoding`; `400 bad_gzip`; `422 invalid` (inclui texto não filtrado, sem ecoar o valor);
`429 rate_limit` (`scope`: `install` ou `ip`, 30 e 100 por dia por padrão).

### `DELETE /v1/sessions/mine`

Corpo `{"install_id": "<uuid>"}` (com `X-Project-Alpha`). Resposta `200 {"deleted": 12}`.

### `GET /v1/insights?vram_class=8&ram_class=16`

Público, sem cabeçalho, em cache por 10 min. Classes de VRAM `≤6` (ou `6`), `8`, `10–12` (ou `10-12`),
`16`, `20+` (ou `20`); de RAM `8`, `16`, `32+` (ou `32`). Sem parâmetros: todas as classes.

```json
{
  "min_sessions": 20,
  "generated_at": "2026-11-28T20:00:00Z",
  "classes": [{
    "vram_class": "8", "ram_class": "16", "sessions": 412,
    "best": {"console": "series-s", "dlss": "performance", "framegen": "0", "mip_drop": "1",
             "sessions": 230, "crash_rate": 0.0348, "median_fps": 21.0, "median_duration_s": 1520},
    "combos": ["... até 5, da mais estável para a menos ..."]
  }]
}
```

Só aparecem classes com 20+ sessões e combinações com 20+ sessões cada. Quando existe a classe do
PC, o mesmo agregado vai para o modelo em `/v1/recommend` como "dados da comunidade" (na mensagem
do usuário, para o prompt do sistema continuar em cache). `COMMUNITY_IN_PROMPT=0` desliga.

---

## Desenvolvimento

```sh
python -m pip install -r server/requirements-dev.txt
python -m pytest server/tests        # sem chamadas reais à API (cliente simulado)
```

Arquivos: `app/main.py` (rotas, limites, erros), `app/schemas.py` (formato do pedido/resposta),
`app/claude.py` (prompt, chamada, custo, conferência da resposta), `app/limits.py` (limites, gasto e cache em SQLite), `app/sessions.py` (relatórios de sessão, retenção, agregados), `app/admin.py` (painel).
