# Obscure Mod Loader

[English](README.md) | **Português**

Carrega arquivos modificados direto de uma pasta `~mods`, **sem precisar extrair,
editar e recompactar os `.hvp`**. Cada mod fica na sua própria pasta, com a
mesma estrutura de arquivos do jogo.

Funciona com texturas, fontes, sons, telas, **vídeos `.bik`** (intros, logo,
fundo do menu, cenas) e **texturas soltas** (`.png`/`.tga`/`.bmp`) extraídas de
`.dic`/`.dip` — sem precisar recompactar o container.

Nenhum arquivo do jogo é alterado. A única coisa instalada é um `dinput8.dll`
na pasta do jogo (que funciona como *proxy* do DirectInput8 original).

---

## Versões suportadas

| Game                     | PC     |
|--------------------------|:------:|
| Obscure 2                |   ✅   |

## Instalação

### Windows — instalador gráfico (mais fácil)

Dê um duplo clique em **`ObscureModLoader.exe`** (ZIP do release ou repositório).

![Instalador](docs/gui.png)

- a pasta do jogo é encontrada sozinha em qualquer Steam Library; se não for,
  use **Browse...** ou arraste a pasta para a janela;
- **INSTALL** copia a `dinput8.dll` e cria a `~mods`;
- **Uninstall** remove a DLL e mantém a `~mods` (marque a caixa para apagar os
  mods também);
- **Open ~mods** abre a pasta de mods.

A interface é em inglês. O Windows pede permissão de administrador quando o jogo
está dentro de `Program Files`; o instalador solicita isso automaticamente. O
EXE usa o .NET Framework que já vem no Windows 10/11, então não há nada extra
para instalar.

> O EXE não tem assinatura digital, então o SmartScreen pode mostrar um aviso:
> escolha **Mais informações** > **Executar assim mesmo**.

### Windows — linha de comando

Pelo ZIP do release (não precisa de Rust):

1. Baixe o ZIP em [Releases](https://github.com/Kapie77/Obscure-ModLoader/releases) e extraia em qualquer pasta.
2. Rode o `install.ps1` no terminal:

```powershell
.\install.ps1
```

Ele copia a DLL pronta `dist\dinput8.dll` para a pasta do jogo e cria a pasta
`~mods`. O jogo é detectado sozinho; para apontar outro caminho:

```powershell
.\install.ps1 -GamePath "D:\Steam\steamapps\common\Obscure2"
```

Para desinstalar:

```powershell
.\uninstall.ps1
```

### Pelo código-fonte (precisa de Rust)

```powershell
.\install.ps1
```

O script compila com o `cargo` (target `i686-pc-windows-msvc`), copia a
`dinput8.dll` recém-compilada para a pasta do jogo e cria a `~mods`. Use
`-SkipBuild` para instalar a `dist\dinput8.dll` sem compilar.

### Na mão

Copie `dist\dinput8.dll` (ZIP do release) ou
`target\i686-pc-windows-msvc\release\dinput8.dll` (build própria) para
`...\steamapps\common\Obscure2\` e crie a pasta `~mods` ao lado do `Obscure2.exe`.

> O jogo já usa `d3d9.dll` (dxwrapper). Não há conflito: o `dinput8.dll` é um
> arquivo separado e o dxwrapper está com `EnableDinput8Wrapper = 0`.

### Linux (Proton/Wine)

O jogo é Windows-only, então no Linux ele roda via **Proton**. A DLL é
exatamente a mesma — o Wine carrega o `dinput8.dll` da pasta do jogo no lugar do
dele.

```bash
cd Obscure-ModLoader
chmod +x install-gui.sh install.sh uninstall.sh build.sh
./install-gui.sh        # zenity (GNOME/Steam Deck) ou kdialog (KDE)
```

Se não houver zenity/kdialog, ele cai no instalador de terminal. Linha de
comando:

```bash
./install.sh            # acha o jogo sozinho (Steam nativa, Flatpak, Snap, libs extras)
# ou: ./install.sh --game-path "/mnt/games/SteamLibrary/steamapps/common/Obscure2"
```

> O ZIP do release preserva o bit de execução dos `.sh`. Se o seu descompactador
> perder, rode `chmod +x install*.sh uninstall.sh build.sh` uma vez.

O `install.sh`:

- procura `Obscure2` em todas as Steam Libraries (inclusive as listadas no
  `libraryfolders.vdf`, e nos caminhos do Flatpak/Snap);
- copia `dist/dinput8.dll` (ou compila/usa a build em `target/`), faz backup do
  `dinput8.dll` existente e cria `~mods` + `modloader.ini`;
- no fim, imprime a opção de inicialização que você precisa colar no Steam.

**No Steam, adicione nas opções de inicialização do Obscure 2:**

```
WINEDLLOVERRIDES="dinput8=n,b" %command%
```

Sem isso o Proton pode usar a `dinput8` nativa dele e ignorar a nossa. Se você
não quer compilar nada, use a DLL pronta em `dist/dinput8.dll`
(`./install.sh --dll dist/dinput8.dll`).

Para desinstalar:

```bash
./uninstall.sh              # mantém a pasta ~mods
./uninstall.sh --remove-mods
```

O `modloader.log` fica em `~mods/modloader.log` (dentro da pasta do jogo, que
no Linux fica na Steam Library). O `~mods` é procurado **sem diferenciar
maiúsculas**, então `~Mods`/`~MODS` também funcionam — e os nomes reais dos
arquivos são preservados, o que importa em filesystems case-sensitive.

> Se o jogo não abrir com a DLL, verifique se o `dxwrapper` está com
> `EnableDinput8Wrapper = 0` no `dxwrapper.ini` (já vem assim) e se você colou a
> opção `WINEDLLOVERRIDES` corretamente.

---

## Como usar

**Cada subpasta de `~mods` é um mod.** Dentro dela você replica a estrutura de
arquivos do jogo:

```
Obscure2\
├─ Obscure2.exe
├─ datapack.hvp
└─ ~mods\
    ├─ modloader.ini
    ├─ modloader.log
    ├─ HD Textures\
    │   ├─ menus\pause_pc.xmc
    │   └─ menus\font_mkabel12.xmc
    ├─ Meu Mod\
    │   ├─ characters\human.hoe
    │   └─ projects\game.xmc
    └─ Outro Mod\
        └─ menus\font_nonserif12.xmc
```

O caminho interno é exatamente o caminho do arquivo dentro do `.hvp` — é o que
o `obscure-hvp extract` produz. Se você extraiu o `datapack.hvp` e ficou com uma
pasta `extracted\menus\...`, `extracted\characters\...`, basta **arrastar essa
pasta inteira** para dentro de `~mods` que ela já vira um mod.

### Nomes com o `.hvp` (opcional)

Se preferir organizar por arquivo de origem, pode incluir o nome do `.hvp` como
primeiro nível — ele é ignorado na busca:

```
~mods\Meu Mod\datapack\menus\pause_pc.xmc     ==  ~mods\Meu Mod\menus\pause_pc.xmc
```

Também funciona com o prefixo `data\` que o motor usa internamente:

```
~mods\Meu Mod\data\menus\pause_pc.xmc         ==  ~mods\Meu Mod\menus\pause_pc.xmc
```

### Prioridade e conflitos

Os mods são aplicados em **ordem alfabética**, e **o último vence**. Ou seja,
se dois mods têm o mesmo arquivo, ganha o que vem depois na ordem alfabética:

```
~mods\01_Base\menus\x.xmc      <- perde
~mods\02_HD\menus\x.xmc        <- ganha
```

Use prefixos numéricos (`01_`, `02_`, …) para controlar a ordem. O
`modloader.log` mostra a ordem efetiva e avisa quando há conflito:

```
mods      : 2 (2 arquivos) - prioridade de cima para baixo
  [1] 02_HD                    1 arquivo(s)
  [2] 01_Base                  1 arquivo(s)
conflito  : menus\x.xmc  ->  02_HD vence 01_Base
```

Para **desativar** um mod sem apagar, renomeie a pasta começando com ponto
(`.Meu Mod`) — pastas ocultas são ignoradas.

### Onde achar o caminho certo

O jeito mais fácil: ative o `trace` no `modloader.ini`, abra o jogo e veja no
`modloader.log` exatamente quais caminhos o motor pede:

```
    open: data\menus\font_mkabel12.xmc
```

O caminho do mod é esse, sem o `data\` (ou com ele, tanto faz).

---

## `modloader.ini`

Fica em `~mods\modloader.ini` (opcional — sem ele tudo fica ligado).

```ini
; 0 desliga o mod loader por completo
enabled = 1

; 0 não grava o modloader.log
log     = 1

; 1 registra TODOS os arquivos que o jogo abre (útil para descobrir caminhos)
trace   = 0

; 0 desliga só a substituição de vídeos .bik (o resto do mod continua)
videos  = 1

; 0 desliga só as texturas soltas .png/.tga/.bmp (o resto do mod continua)
textures = 1
```

O log é gravado em `~mods\modloader.log` (se não for possível escrever ali, cai
para `%LOCALAPPDATA%\Obscure2ModLoader\modloader.log`).

---

## Como editar os arquivos

Fluxo normal:

1. **Extrair** o `.hvp` com o [obscure-hvp](https://github.com/YouKnow-sys/obscure-hvp):
   ```
   obscure-hvp extract datapack.hvp extracted
   ```
   Ou, para pegar só um arquivo (datapack tem ~885 MB):
   ```
   python tools\hvp.py list    "C:\...\Obscure2\datapack.hvp" "menus/"
   python tools\hvp.py extract "C:\...\Obscure2\datapack.hvp" pause_pc.xmc out\menus\pause_pc.xmc
   ```
2. **Editar** o arquivo.
3. **Copiar** para `~mods\<Nome do Mod>\menus\pause_pc.xmc` — pronto, não precisa
   recompactar.

### Texturas soltas (`.png`, `.tga`, `.bmp`) — recomendado

O *Obscure Texture Tool* extrai cada textura de um `.dic`/`.dip` como
`<nome>.png` dentro de uma pasta com o nome do container. Jogue essa pasta
direto em `~mods` — não precisa reconstruir o `.dic`:

```
~mods\Meu Mod\datapack\texpc_pc\font_nonserif12.png
~mods\Meu Mod\texpc_pc\font_nonserif12.png            <- também vale
~mods\Meu Mod\levels\a\a000\lvl_pc\parede.png
```

Regras:

- o nome da pasta (sem extensão) é o container: `texpc_pc\` → `texpc_pc.dic`,
  `levels\a\a000\lvl_pc\` → `levels\a\a000\lvl_pc.dic`;
- só pastas terminadas em `_pc` (ou `texpc`) são tratadas como pacote de textura;
- o nome do arquivo (sem extensão) é o nome da textura dentro do container;
- a imagem pode ter qualquer tamanho: é redimensionada para o tamanho original;
- só o **mip 0** é substituído (os mips menores continuam os originais), igual
  ao que a ferramenta faz;
- formatos suportados: **PNG** (8 bits, inclusive paleta/cinza), **TGA**
  (24/32 bpp, com ou sem RLE) e **BMP** (24/32 bpp sem compressão).

O loader pega o container original do próprio mod (se você também tiver posto um
`.dic`/`.dip`) ou do `.hvp` do jogo, aplica as imagens em memória e grava o
resultado em `~mods\.cache\`. O `.hvp` nunca é alterado. O log mostra cada
textura aplicada e o arquivo gerado.

Se preferir o fluxo antigo, também funciona: reconstrua o `.dic`/`.dip` inteiro
na ferramenta e jogue o arquivo pronto na pasta do mod.

### Vídeos (`.bik`)

Os vídeos ficam em `kinepack.hvp` (`kines/videospc/...`) e também funcionam:

```
~mods\Meu Mod\kinepack\kines\videospc\menu.bik
~mods\Meu Mod\kines\videospc\menu.bik        <- também vale (sem o "kinepack\")
```

O nome do arquivo é o que importa (`menu.bik`, `mrs.bik`, `en\01_1.bik`, …). Para
descobrir quais existem:

```
python tools\hvp.py list "C:\...\Obscure2\kinepack.hvp" "kines/videospc"
```

O vídeo precisa ser **Bink 1** (`BIKi`/`BIKb` no começo do arquivo), que é o
formato do jogo — os `.bik` da versão Wii, por exemplo, funcionam.

---

## Como funciona (técnico)

O `Obscure2.exe` importa **apenas** `DirectInput8Create` de `DINPUT8.dll`, então
o proxy é trivial e não precisa de `.ini` nem launcher.

No carregamento do DLL, o mod loader:

1. varre `~mods` e monta um índice `caminho interno -> arquivo` (cada subpasta é
   um mod; conflitos são resolvidos pelo último em ordem alfabética);
2. instala um *inline hook* de 5 bytes em `CZFile::Open`
   (`Obscure2.exe+0x1935E0`, VA `0x005935E0`).

Para cada abertura de leitura (`mode == 1`):

1. o caminho é normalizado para a chave interna (`data\menus\pause_pc.xmc` →
   `menus\pause_pc.xmc`);
2. se a chave existir no índice, o ponteiro do argumento é trocado pelo caminho
   absoluto do arquivo do mod;
3. o motor não acha essa chave na árvore de diretórios dos `.hvp` e cai no
   *fallback* `_fopen(caminho)`, que abre o arquivo do mod.

Tudo é feito com um trampolim + thunk gerados em memória; os bytes originais do
jogo nunca são gravados em disco. O índice é montado uma vez por execução —
adicione/remova mods e reinicie o jogo.

### Hook de vídeo (`.bik`)

Vídeo não passa pelo `CZFile::Open`: o motor abre `KINEPACK.HVP`, posiciona o
arquivo na entrada do vídeo e chama `BinkOpen(handle, 0x804000)`. Por isso o mod
loader também patcheia a IAT de `binkw32.dll!BinkOpen`:

1. no início, lê o diretório do `kinepack.hvp` e monta `offset do arquivo ->
   CRC32 do nome` (é assim que o `.hvp` indexa: CRC32 do nome em minúsculas);
2. quando o Bink recebe um *handle*, o loader pergunta a posição atual
   (`SetFilePointer(..., FILE_CURRENT)`) e descobre qual `.bik` é;
3. se algum mod tiver esse `.bik`, o Bink é chamado com o **caminho** do arquivo
   do mod (flags de handle removidas) em vez do handle do `.hvp`.

Se nada casar, o handle original é repassado — o vídeo do arquivo toca normal.
Com `videos = 0` o hook do Bink nem é instalado.

### Texturas soltas (`.dic`/`.dip`)

O motor abre o container pelo caminho normal (`data\texpc_pc.dic`), então não é
preciso um hook novo. Antes da busca normal, o loader:

1. vê se a chave é um `.dic`/`.dip` e se existe uma pasta de texturas soltas
   correspondente (ex.: `texpc_pc\`);
2. pega os bytes do container: do mod (se ele também trouxe o `.dic`) ou do
   `.hvp` do jogo (descomprimindo LZO1X quando necessário);
3. percorre a lista de texturas do container e, para cada imagem solta com o
   mesmo nome, codifica o **mip 0** no formato original (BGRA8, RGB565 ou
   A1R5G5B5), redimensionando se preciso;
4. grava o container resultante em `~mods\.cache\<crc>.dic` e entrega esse
   caminho ao motor (a busca no `.hvp` falha e o `_fopen` abre o cache).

O formato é `u32 count` seguido de, por textura, nome + dimensões + formato +
tamanho/dados de cada mip. `.dic` é big-endian; `.dip` é little-endian (com um
`u32` extra no começo). Só o mip 0 muda, então o tamanho do container é
preservado.

### Compatibilidade

O hook valida o prólogo (`55 8B EC 6A FF`) antes de patch. Se o Steam atualizar
o `Obscure2.exe` e o endereço mudar, o log mostra:

```
hook      : FAILED (prologue mismatch or alloc failure)
```

e o jogo roda normalmente, só sem mods. Nesse caso é preciso reencontrar a
função `CZFile::Open` e atualizar `CZFILE_OPEN_VA` em `src/lib.rs`.

---

## Limitações

- Só é possível **substituir** arquivos que o jogo pede. Não é possível
  adicionar conteúdo novo que o motor não referencie.
- Arquivos abertos por outros meios (Steam, saves, `options.xml`) não são
  interceptados.
- O índice é montado no início da execução: **reinicie o jogo** depois de
  adicionar ou remover mods.
- Os vídeos usam a posição do `KINEPACK.HVP` para serem identificados; se um dia
  o jogo abrir vídeo de outro `.hvp`, o hook precisa ser estendido.
- Texturas soltas só substituem o **mip 0**; os mips menores continuam os
  originais (é o mesmo comportamento da ferramenta). Como o tamanho do mip 0 é
  fixo, a imagem é redimensionada para as dimensões originais.
- Só pastas terminadas em `_pc` (ou `texpc`) são reconhecidas como pacote de
  textura. Um container com outro nome precisa ser enviado inteiro (`.dic`).
- O container reconstruído é gravado em `~mods\.cache\` na primeira vez que o
  jogo o abre; se você editar a imagem, reinicie o jogo (o cache é regravado).

---

## Estrutura do projeto

```
src/lib.rs          implementação (varredura dos mods + hooks + proxy dinput8)
src/texture.rs      containers .dic/.dip: parse, mip 0, PNG/TGA/BMP, LZO1X
Cargo.toml
ObscureModLoader.exe  instalador gráfico do Windows (não usa .cmd)
gui/Installer.cs      código da interface (C# WinForms)
gui/app.manifest      manifesto do Windows (DPI, sem forçar UAC)
gui/app.ico           ícone do EXE
gui/background.jpg    arte de fundo do instalador
gui/icon.png          ícone usado nos diálogos do Linux
docs/gui.png          print do instalador usado neste README
install.ps1         instalador por linha de comando (Windows)
uninstall.ps1       desinstalador por linha de comando (Windows)
install.sh          instalador do Linux (Proton/Wine)
uninstall.sh        desinstalador do Linux
install-gui.sh      instalador gráfico do Linux (zenity/kdialog)
build.sh            compila cross para Windows 32-bit (Linux, mingw-w64)
dist/dinput8.dll    DLL pronta (não precisa compilar)
tools/hvp.py        leitor de .hvp + descompressor LZO1X (list/extract/dump)
tools/parse_hvp.py  inspeção crua do cabeçalho de um .hvp
tools/imports.py    dump da tabela de imports de um PE
tools/exports.py    dump da tabela de exports de um PE
tools/build-gui.ps1 gera o ObscureModLoader.exe (usa o csc do .NET Framework)
tools/detect-game.ps1 / detect-game.sh  acham o Obscure 2 nas Steam Libraries
tools/make_release.ps1     gera o ZIP de release (Windows + Linux)
```

O fundo do instalador é uma arte do Obscure 2; todos os assets do jogo
continuam propriedade dos seus donos.

Build manual (Windows):

```powershell
rustup target add i686-pc-windows-msvc
cargo build --release --target i686-pc-windows-msvc
```

Build manual (Linux, cross-compile):

```bash
sudo apt install mingw-w64
rustup target add i686-pc-windows-gnu
./build.sh
```
