# Obscure Mod Loader

[English](README.md) | **Português**

Carrega arquivos modificados direto de uma pasta `~mods`, **sem precisar extrair,
editar e recompactar os `.hvp`**, para **Obscure 1, Obscure 2 e Final Exam**.
Cada mod fica na sua própria pasta, com a mesma estrutura de arquivos do jogo.

Funciona com texturas, fontes, sons, telas, vídeos (`.bik` nos jogos Obscure,
`.ogv` no Final Exam) e **texturas soltas** (`.png`/`.tga`/`.bmp`): basta
colocar a imagem ao lado do container `.dic`/`.dip` ou do `.hvt` do Final Exam
que ela substitui — sem recompactar nada.

Nenhum arquivo do jogo é alterado. A única coisa instalada é um `dinput8.dll`
na pasta do jogo (que funciona como *proxy* do DirectInput8 original). A mesma
DLL serve para os três jogos e escolhe o perfil pelo nome do executável.

---

## Versões suportadas

| Jogo / versão                                           | PC         |
|---------------------------------------------------------|:----------:|
| Obscure 1 — GOG, Steam, varejo russo (CD da 1C)         | ✅         |
| Obscure 1 — varejo (R.G. Mechanics)                     | ✅         |
| Obscure 1 — demo americana (Dreamcatcher)               | ✅         |
| Obscure 1 — varejo chinesa (SafeDisc)                   | ✅ só XP   |
| Obscure 2 — Steam                                       | ✅         |
| Obscure 2 — varejo (R.G. Mechanics)                     | ✅         |
| Final Exam — Steam (jogo completo)                      | ✅         |
| Final Exam — demo da Steam                              | ✅         |

Todas as builds de PC acima aceitam a **correção opcional de widescreen (16:9)**,
exceto o Final Exam, que já renderiza Hor+ a 16:9 e não precisa de nada. O
status exato de cada versão está em
[Widescreen por versão](#widescreen-por-versão).

As **versões GOG, Steam e de varejo russo (CD da 1C) do Obscure 1** usam o mesmo
perfil `Obscure.exe` e os mesmos arquivos `HV PackFile`. Existem duas builds (com
e sem frame pointer), então o loader tem assinatura e prólogo para cada uma e usa
a que combinar.

A **demo americana do Obscure 1** (instalada pela demo da Dreamcatcher) também é
suportada. O StarForce apenas atrasa a instalação do hook até o executável ser
descompactado (veja [Compatibilidade](#compatibilidade)).

A **versão GOG do Obscure 1** traz o mesmo `Obscure.exe` da build de varejo da
R.G. Mechanics (byte a byte), então não precisa de perfil separado: a detecção
do jogo, os hooks de mod e o patch nativo de widescreen batem com a build de
varejo descrita abaixo.

As **versões de varejo do Obscure 1 e do Obscure 2 da R.G. Mechanics** também
são suportadas. O Obscure 1 de varejo bate com a assinatura sem frame pointer
que já existia (`hook_target: 0x0053DF70`) e lê os mesmos arquivos `HV PackFile`.
O Obscure 2 de varejo precisa de uma assinatura própria sem frame pointer
(`SIG_OBSCURE2_NOFP`, `hook_target: 0x00572760`). Os dois executáveis de varejo
importam `d3d8.dll`. A correção opcional de widescreen tem um conjunto de patches
nativos próprio para o Obscure 1 de varejo, para a build Steam do Obscure 2 e
para a build de varejo do Obscure 2 (que é anamórfica; veja
[Widescreen](#widescreen-169)).

As builds Direct3D 8 são alcançadas sem o wrapper d3d8to9: quando nenhum perfil
do motor bate (varejo russo do CD da 1C, demo americana), o loader patcheia o
`Direct3DCreate8` dentro do `d3d8.dll` na memória e aplica o hook genérico de
projeção Hor+. A demo americana já renderiza a cena 3D em Hor+ a 16:9 por conta
própria, então nela a opção não muda a cena 3D. Mesmo assim ela corrige o HUD de
itens, que a demo desenha em parte abaixo da borda inferior de um quadro
1920x1080 (veja [Widescreen](#widescreen-169)).

A **versão de varejo chinesa do Obscure 1** (SafeDisc) é suportada **só no
Windows XP, por enquanto**, com a DLL compatível com XP descrita em
[Windows XP (versão chinesa de varejo)](#windows-xp-versão-chinesa-de-varejo).

## Instalação

### Windows — instalador gráfico (mais fácil)

Dê um duplo clique em **`ObscureModLoader.exe`** (ZIP do release ou repositório).

![Instalador](docs/gui.png)

- o campo de caminho começa **vazio**, com a dica
  `Game folder (e.g. C:\Program Files\Obscure)`: digite a pasta, use
  **Browse...** ou arraste a pasta do jogo para a janela. A detecção automática
  (Steam Libraries, GOG Galaxy, "App Paths", registros de desinstalação e pastas
  comuns) só abre o **Browse...** na pasta encontrada, então a janela nunca
  parece presa ao Obscure 2;
- o plano de fundo muda conforme a pasta selecionada: `default.png` quando nada
  está selecionado e depois a arte do Obscure 1, do Obscure 2 ou do Final Exam;
- **INSTALL** copia a `dinput8.dll` e cria a `~mods`; ele assume a cor do jogo
  selecionado (Obscure 1 azul, Obscure 2 roxo, Final Exam verde). Quando o loader
  já está instalado e é igual à build que acompanha o instalador, o botão fica
  desabilitado; se o ZIP do release trouxer uma `dinput8.dll` mais nova, ele volta
  a ficar ativo para atualizar a pasta;
- **Widescreen fix (16:9)** liga a correção opcional de projeção Hor+ do
  Obscure 1 (Steam, GOG, varejo russo, varejo R.G. Mechanics e demo americana)
  e do Obscure 2 (Steam e varejo R.G. Mechanics). Fica desligada por padrão e
  desabilitada no Final Exam (veja as
  [observações de widescreen](#widescreen-169)). Mudar a opção depois de
  instalado reativa o INSTALL para aplicar a nova configuração;
- o **D3D8 -> D3D9 wrapper** opcional fica recuado logo abaixo da opção de
  widescreen (é um extra para as mesmas builds, não uma segunda correção) e só
  aparece para a build Direct3D 8 do Obscure 1. Ele instala o `d3d8to9` (crosire,
  BSD 2-Clause) para eliminar o engasgo do caminho legado `d3d8thk` no Windows
  moderno. Desmarcado, nenhuma `d3d8.dll` é instalada (uma existente é removida)
  e o jogo continua no renderizador Direct3D 8 nativo; ele não é necessário para
  a correção de widescreen (veja as
  [observações do wrapper](#engasgo-na-build-de-varejo-direct3d-8)). Os ícones
  **i** explicam cada opção ao passar o mouse;
- **Uninstall** (vermelho) remove a DLL e mantém a `~mods`; a caixa ao lado
  também apaga a `~mods` e todos os mods instalados;
- **Open ~mods** abre a pasta de mods.

A interface é em inglês. O Windows pede permissão de administrador quando o jogo
está dentro de `Program Files`; o instalador solicita isso automaticamente. O
instalador também dá permissão de escrita na `~mods` para usuários normais, para
que os mods possam ser colocados na pasta e o log seja gravado ali (senão o
Windows pode redirecioná-lo para `%LOCALAPPDATA%\VirtualStore\...`). O EXE usa o
.NET Framework que já vem no Windows 10/11, então não há nada extra para
instalar.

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
`~mods`. O jogo é detectado sozinho (Steam Libraries, GOG Galaxy e pastas
comuns; Obscure 2 primeiro, depois Obscure 1 e Final Exam, completo ou demo);
para apontar outro caminho:

```powershell
.\install.ps1 -GamePath "D:\Steam\steamapps\common\Obscure2"
.\install.ps1 -GamePath "D:\Steam\steamapps\common\Obscure"
.\install.ps1 -GamePath "D:\Steam\steamapps\common\Final Exam"
```

Na build Direct3D 8 da R.G. Mechanics do Obscure 1 o script também copia a
`dist\d3d8.dll` opcional (d3d8to9) para a pasta do jogo; use `-NoWrapper` para
pular. No Windows XP e nos instaladores para Linux o wrapper não é usado.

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
`-SkipBuild` para instalar a `dist\dinput8.dll` sem compilar. A build normal
targeta Windows Vista ou mais novo; no Windows XP o script sempre usa a
`dist\dinput8_xp.dll` pronta.

### Na mão

Copie `dist\dinput8.dll` (ZIP do release) ou
`target\i686-pc-windows-msvc\release\dinput8.dll` (build própria) para a pasta
que contém o executável do jogo, e crie a pasta `~mods` ao lado dele:

```
...\steamapps\common\Obscure2\     (Obscure2.exe)
...\steamapps\common\Obscure\      (Obscure.exe)
...\steamapps\common\Final Exam\   (final_exam.exe)
```

> O Obscure 2 já usa `d3d9.dll` (dxwrapper). Não há conflito: o `dinput8.dll` é
> um arquivo separado e o dxwrapper está com `EnableDinput8Wrapper = 0`.

### Windows XP (versão chinesa de varejo)

A versão chinesa de varejo do Obscure 1 é uma build de Windows XP empacotada com
SafeDisc. A DLL normal importa APIs de Vista+, então o ZIP do release também traz
um par compatível com XP:

```
dist\dinput8_xp.dll     proxy compatível com XP
dist\xpcompat.dll       DLL auxiliar carregada pelo proxy XP
```

No Windows XP, o `install.ps1` detecta o sistema e usa esse par automaticamente:

```powershell
.\install.ps1 -GamePath "C:\Program Files\Obscure"
```

Para instalar na mão, copie os dois arquivos para a pasta do jogo e renomeie o
proxy:

```
C:\Program Files\Obscure\dinput8.dll    <- dist\dinput8_xp.dll
C:\Program Files\Obscure\xpcompat.dll   <- dist\xpcompat.dll
```

Observações:

- Mantenha o CD original montado. O loader não contorna o SafeDisc; ele espera o
  packer descompactar o `Obscure.exe` e só então instala o hook.
- O `ObscureModLoader.exe` gráfico targeta Windows moderno. No XP use o
  `install.ps1` ou copie os dois arquivos na mão.
- A DLL de XP também carrega em versões mais novas do Windows, mas a
  `dist\dinput8.dll` normal é menor e é a usada pelo instalador nesses sistemas.
- Texturas e mods de arquivos soltos funcionam na build chinesa. As cutscenes
  ficam no `datapack.hvp` em vez do `kinepack.hvp`, então overrides de vídeo
  `.bik` não fazem parte do caminho testado nessa versão.

### Linux (Proton/Wine)

Os jogos são Windows-only, então no Linux rodam via **Proton**. A DLL é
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
# ou: ./install.sh --game-path "/mnt/games/SteamLibrary/steamapps/common/Obscure"
# ou: ./install.sh --game-path "/mnt/games/SteamLibrary/steamapps/common/Final Exam"
```

> O ZIP do release preserva o bit de execução dos `.sh`. Se o seu descompactador
> perder, rode `chmod +x install*.sh uninstall.sh build.sh` uma vez.

O `install.sh`:

- procura `Obscure2`, `Obscure`, `Final Exam` e `Final Exam Demo` em todas as
  Steam Libraries (inclusive as listadas no `libraryfolders.vdf`, e nos caminhos
  do Flatpak/Snap);
- copia `dist/dinput8.dll` (ou compila/usa a build em `target/`), faz backup do
  `dinput8.dll` existente e cria `~mods` + `modloader.ini`;
- no fim, imprime a opção de inicialização que você precisa colar no Steam.

**No Steam, adicione nas opções de inicialização do jogo:**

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

No Windows, um jogo instalado em `Program Files` pode ter uma cópia virtualizada
antiga do log em
`%LOCALAPPDATA%\VirtualStore\Program Files (x86)\...\~mods\modloader.log`. O
instalador dá permissão de escrita na `~mods` real, mas uma cópia existente no
VirtualStore pode sobrescrevê-la; apague essa cópia se o log parecer antigo.

> Se o jogo não abrir com a DLL, verifique se o `dxwrapper` está com
> `EnableDinput8Wrapper = 0` no `dxwrapper.ini` (o Obscure 2 já vem assim) e se
> você colou a opção `WINEDLLOVERRIDES` corretamente.

---

## Como usar

**Cada subpasta de `~mods` é um mod.** Dentro dela você replica a estrutura de
arquivos do jogo — exatamente o caminho dentro do `.hvp`, **sem** o prefixo
`data\` que o motor usa internamente (o Final Exam guarda os caminhos com barra
normal, que também funcionam).

Dois nomes são reservados: `modloader_cache` (criada automaticamente para os
`.hvt` reconstruídos do Final Exam) e qualquer pasta começando com `.` são
ignoradas pela varredura de mods — não coloque um mod ali.

### Obscure 2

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

### Obscure 1

```
Obscure\
├─ Obscure.exe
├─ datapack.hvp
├─ kinepack.hvp
└─ ~mods\
    ├─ modloader.ini
    ├─ Meu Mod\
    │   ├─ _common\gdatas.ini
    │   ├─ _levels\a\a000\a000_npc\bark01.png
    │   └─ _videopc\cin01.bik
    └─ Outro Mod\
        └─ _texts\en.lng
```

A demo americana (`Dreamcatcher\Obscure`) usa o mesmo layout e perfil: a pasta
`~mods` fica ao lado do `obscure.exe`, e os arquivos da demo
(`datapack.hvp`, `datacach.hvp`, `strmpack_pc.hvp`) são lidos do mesmo jeito. Ela
já renderiza a cena 3D em Hor+ a 16:9; a opção de widescreen continua aceita e o
loader instala o hook inline de Direct3D 8 usado pelas builds sem perfil do
motor. Com `widescreen = 1` ele também traz os dois slots de itens de volta para
dentro do quadro, então o HUD deixa de ser cortado embaixo (veja
[Widescreen](#widescreen-169)).

### Final Exam

```
Final Exam\
├─ final_exam.exe
├─ data.hvp
├─ load.hvp
├─ cache.hvp
└─ ~mods\
    ├─ modloader.ini
    ├─ Meu Mod\
    │   ├─ common\fonts\carton_six.ttf
    │   ├─ common\shaders\glass.zfx
    │   └─ common\ui\textures_hd\arrow.hvt
    └─ Outro Mod\
        └─ common\videos\dash.ogv
```

A **demo da Steam** (`Steam\steamapps\common\Final Exam Demo`) usa o mesmo perfil
`final_exam.exe`, o mesmo layout de `~mods` e os mesmos arquivos `.hvp`, então os
mods funcionam exatamente do mesmo jeito. O executável dela é empacotado com
SteamStub: o hook é instalado na nova tentativa depois que o stub descriptografa
a `.text`, e a fábrica de arquivos fica em `0x00C4F0D0` em vez de `0x00C505F0`.

O Final Exam (motor Zoe) usa caminhos com barra normal internamente, mas o mod
pode usar `\` ou `/` — os dois são normalizados. Use o `tools/hvpfe.py` para ver
os caminhos exatos e extrair arquivos.

Depois de o jogo ser morto, travar ou ser fechado pelo Gerenciador de Tarefas, o
Final Exam mostra um diálogo próprio: *"The application was not correctly closed
when last executed. The graphics options could be the cause..."*. Ele vem do
jogo (não do loader) e só pergunta se as opções de vídeo devem ser
redefinidas — responder **No** mantém tudo, **Yes** volta aos padrões.

O caminho interno é exatamente o caminho do arquivo dentro do `.hvp` — é o que
o `tools/hvp1.py` (Obscure 1), o `tools/hvp.py` (Obscure 2) ou o
`tools/hvpfe.py` (Final Exam) mostra. Se você extraiu o arquivo inteiro e ficou
com uma pasta `extracted\_common\...`, `extracted\menus\...` ou
`extracted\common\...`, basta **arrastar essa pasta inteira** para dentro de
`~mods` que ela já vira um mod.

### Nomes com o `.hvp` (opcional)

Se preferir organizar por arquivo de origem, pode incluir o nome do `.hvp` como
primeiro nível — ele é ignorado na busca:

```
~mods\Meu Mod\datapack\menus\pause_pc.xmc     ==  ~mods\Meu Mod\menus\pause_pc.xmc
~mods\Meu Mod\kinepack\_videopc\cin01.bik     ==  ~mods\Meu Mod\_videopc\cin01.bik
```

Também funciona com o prefixo `data\` que o motor usa internamente:

```
~mods\Meu Mod\data\menus\pause_pc.xmc         ==  ~mods\Meu Mod\menus\pause_pc.xmc
~mods\Meu Mod\data\_common\gdatas.ini         ==  ~mods\Meu Mod\_common\gdatas.ini
~mods\Meu Mod\data\common\fonts\carton_six.ttf == ~mods\Meu Mod\common\fonts\carton_six.ttf
```

Os nomes de arquivo reconhecidos são `datapack`, `cachpack`, `loadpack`,
`strmpack`, `kinepack`, além de `data`/`load`/`cache` (Final Exam).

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
    open: data\_common\gdatas.ini
    open: common\fonts\carton_six.ttf  (flags 0)
```

O caminho do mod é esse, sem o `data\` (ou com ele, tanto faz). No Final Exam o
loader também remove os nomes `load\`/`cache\` dos arquivos.

---

## Widescreen (16:9)

O Obscure 1 e o Obscure 2 foram feitos em torno de uma projeção fixa, então
mudar só a resolução nas opções do jogo estica a imagem: a cena 3D mantém o
campo de visão original e tudo fica mais "largo". O loader pode corrigir isso
opcionalmente com uma câmera Hor+: o campo de visão vertical é preservado e o
horizontal cresce para preencher a tela.

A correção nativa do motor parte do **patch de widescreen da comunidade, do
Killer-M**, creditado como origem dos pontos de patch e do comportamento
pretendido do motor. A implementação é nossa nos dois jogos: sequências de
instruções próprias, caves montadas na inicialização numa página de
`VirtualAlloc` e endereços relativos ao módulo (RVAs), então nada é gravado em
padding executável e a correção não depende de a imagem carregar numa base fixa.
As duas builds do Obscure 1 e as duas builds do Obscure 2 usam essa abordagem.

No Obscure 1 a build da Steam libera o quadro 3D interno
para o back buffer; a build de varejo da R.G. Mechanics (que o GOG traz sem
alterações) já desenha o quadro em largura total. Nas duas o FOV vertical é
travado na referência 4:3, o FOV horizontal é recalculado a partir do aspecto
real e os vídeos pré-renderizados 4:3 continuam em 4:3. Como o FOV horizontal também
alimenta o frustum de culling do motor, os objetos das faixas laterais deixam de
ser descartados — cadeiras, mesas e portas permanecem visíveis em vez de
aparecerem só quando o jogador se aproxima. O HUD, os marcadores de itens do
cenário e a camada de escuridão mantêm o tamanho e a posição normais.

A exceção é o HUD de itens rápidos. O motor ancora os dois slots abaixo do
quadro de referência 4:3, então a parte de baixo deles fica fora de um quadro
16:9 baixo (a 1920x1080 os slots chegam a y = 1128). O loader detecta esses
desenhos 2D (triângulos `XYZRHW` em espaço de tela, stride 28) cuja borda
inferior cai abaixo do back buffer, copia só esses vértices para um buffer na
pilha, sobe-os pelo excedente mais 1/90 da altura do quadro e os envia por
`DrawPrimitiveUP`. Os vertex buffers do jogo nunca são alterados, todo outro
elemento mantém a posição exata em pixels, e o passo é ignorado em 4:3 ou
quando o desenho já cabe. Ele é instalado tanto no caminho nativo Direct3D 8
quanto no caminho Direct3D 9 do `d3d8to9` e só roda com a opção de widescreen
ligada.

A **build Steam do Obscure 2** recebe o mesmo comportamento com um perfil
próprio: o quadro é liberado, o FOV vertical é travado em 4:3, o FOV horizontal e
o frustum de culling seguem o aspecto real, e o HUD é escalado pela altura do
viewport para ficar no tamanho 4:3. O resultado é uma imagem 16:9 de largura
total para o mundo e os menus.

A **build de varejo do Obscure 2 da R.G. Mechanics (Direct3D 8)** é anamórfica: o
motor sempre monta uma projeção 4:3 (`m[0]/m[5] = 0.75`) e a GPU estica esse
quadro até o back buffer configurado. A correção redireciona o numerador de
`m[0]` para um float em tempo de execução, `(height/width) * 4/3`, então o quadro
chega ao back buffer com pixels quadrados: a 1920x1080 o fator é 0.75, a 4:3 é
1.0. O FOV vertical, as camadas 2D, o HUD e as cutscenes Bink não são alterados.

Fica **desligado por padrão**. Ligue pela caixa **Widescreen fix (16:9)** no
instalador ou adicionando esta linha em `~mods\modloader.ini`:

```ini
widescreen = 1
```

Observações:

- coloque o próprio jogo numa resolução 16:9 (por exemplo 1920x1080) nas opções
  de vídeo; a correção usa o aspecto do viewport atual;
- a correção faz patches na memória do executável (nenhum arquivo é alterado).
  As builds da Steam e de varejo (R.G. Mechanics e GOG, que traz o mesmo
  executável) do Obscure 1, a build Steam do Obscure 2 e a build de varejo do
  Obscure 2 têm cada uma sua
  assinatura de bytes verificada. Nada é gravado a menos que todos os pontos
  daquela build batam (originais ou já corrigidos), e a cave de tempo de execução
  só é usada quando um salto de 32 bits alcança o endereço. Se nenhuma assinatura
  bater, o loader cai no hook genérico de projeção: numa build Direct3D 9 ele
  patcheia o import de `Direct3DCreate9` no módulo principal (ou no wrapper
  `d3d8to9`) e numa build Direct3D 8 nativa ele patcheia o `Direct3DCreate8`
  dentro do `d3d8.dll` na memória. É assim que a **build de varejo russa (CD da
  1C)** do Obscure 1 ganha widescreen, e a **demo americana** já renderiza Hor+
  sozinha (o hook é instalado, mas a demo nunca manda uma projeção por ele). O
  wrapper d3d8to9 não é necessário para a correção de widescreen. O Final Exam
  já renderiza Hor+ a 16:9 (a projeção do mundo é uma razão fixa de 9/16,
  exatamente 16:9), então não precisa de correção e a caixa fica desabilitada;
- no Linux/Proton não é preciso nada além do override da DLL: as duas correções
  usam apenas a base do módulo informada por `GetModuleHandleW` e uma página de
  `VirtualAlloc`, então não dependem de o executável carregar em `0x400000` nem
  de uma região de padding gravável dentro da imagem;
- no Obscure 1 a cena 3D preenche a tela e o HUD 2D, os ícones de itens e os
  marcadores de itens do cenário mantêm o tamanho e a posição normais; fades de
  troca de sala e vídeos pré-renderizados 4:3 ficam em 4:3. Na build Steam a
  abertura com o logo (`mrs.bik`) preenche a tela: a origem é um vídeo quadrado
  512x512 que o motor sempre estica numa faixa 16:9 (no quadro 4:3 original ele
  aparecia como uma faixa com tarjas); com o quadro liberado para 16:9 o loader
  alarga essa faixa para a tela inteira, mantendo as proporções 16:9 originais
  da imagem. A abertura do Obscure 2 já é nativa 1024x576 (16:9) e preenche a
  tela. A demo americana já
  renderiza Hor+; com a opção, o único ganho ali é o HUD de itens, cujos slots
  voltam para dentro do quadro;
- no Obscure 2 Steam o mundo e os menus preenchem a tela e o HUD fica no tamanho
  4:3 original. As cutscenes são vídeos Bink 16:9 separados e o patch não mexe no
  player de vídeo: elas já preenchem a tela antes da correção, na própria
  resolução (baixa) do arquivo;
- no Obscure 2 de varejo o mundo e a arte de fundo ficam em 16:9 com pixels
  quadrados; os menus, o HUD e as legendas em 4:3 mantêm o tamanho original e
  continuam centralizados, e as cutscenes seguem exatamente como antes;
- desligar a opção restaura a renderização original exatamente (os patches na
  memória só são aplicados com a opção ligada);
- se a correção nativa e o hook de reserva não puderem ser instalados, o jogo
  roda exatamente como antes e o log mostra `widescreen: engine patch not
  applied ...` e/ou `widescreen: NOT installed ...`;
- instalações por linha de comando aceitam `--widescreen` e `--no-widescreen`.

### Widescreen por versão

| Jogo / versão                              | Widescreen (16:9)                     |
|--------------------------------------------|---------------------------------------|
| Obscure 1 — Steam                          | ✅ patch do motor + HUD               |
| Obscure 1 — varejo / GOG (R.G. Mechanics)  | ✅ patch do motor + HUD               |
| Obscure 1 — varejo russo (CD da 1C)        | ✅ hook genérico Direct3D 8 + HUD     |
| Obscure 1 — demo americana (Dreamcatcher)  | ✅ Hor+ nativo + HUD                  |
| Obscure 1 — varejo chinês (SafeDisc)       | ✅ só no Windows XP                   |
| Obscure 2 — Steam                          | ✅ patch do motor                     |
| Obscure 2 — varejo (R.G. Mechanics)        | ✅ patch do motor                     |
| Final Exam — Steam (jogo completo e demo)  | ✅ 16:9 nativo, nada a ligar          |
| Versões de PS2, PSP e Wii                  | ❌ não suportado                      |

As versões de console não são alcançadas pelo loader: nessas plataformas não há
injeção de `dinput8.dll`, então a correção de widescreen (e o wrapper D3D) só
existem para as builds de PC acima.

### Engasgo na build de varejo Direct3D 8

A build de varejo da R.G. Mechanics (e a versão GOG, que traz o mesmo
executável) do Obscure 1 renderiza em Direct3D 8 e chega à GPU pelo caminho
legado `d3d8thk`, que engasga no Windows moderno — correr, virar ou abrir uma
sala podia perder frames mesmo com o tempo de quadro normal. A correção nativa
de widescreen foi medida separadamente e não é a causa.

A caixa opcional **D3D8 -> D3D9 wrapper** copia o `d3d8to9` 1.9.2 de Patrick
Mours (crosire) como `d3d8.dll` ao lado do `Obscure.exe`. A caixa vem marcada
por padrão na build Direct3D 8 do Obscure 1 (pode ser desmarcada para pular o
wrapper). O wrapper converte as
chamadas Direct3D 8 para Direct3D 9, que é o que a build da Steam já faz
nativamente. A apresentação em jogo então fica em 60 fps (vsync) sem quedas
sustentadas.

O wrapper é independente da correção de widescreen: builds sem perfil do motor
são alcançadas patchando o `Direct3DCreate8` dentro do `d3d8.dll` diretamente,
com ou sem o d3d8to9.

- só é tratado na build Direct3D 8 do **Obscure 1**; a build da Steam e o
  Obscure 2 não são tocados (o Obscure 2 mantém o `d3d8.dll`/wrapper dele, se
  houver);
- o instalador grava `d3d8.dll.modloader` ao lado, então o **Uninstall** remove
  só a cópia que ele adicionou; um `d3d8.dll` existente é copiado para
  `d3d8.dll.modloader-bak` e restaurado na desinstalação;
- a instalação por linha de comando usa `-NoWrapper` para pular e `--no-wrapper`
  no modo headless da GUI; os instaladores para Linux/Proton não incluem o
  wrapper;
- licença: BSD 2-Clause, veja `dist\d3d8to9-LICENSE.txt`
  ([github.com/crosire/d3d8to9](https://github.com/crosire/d3d8to9)).

---

## `modloader.ini`

Fica em `~mods\modloader.ini` (opcional — sem ele tudo fica ligado). O mesmo
arquivo serve para os três jogos.

```ini
; 0 desliga o mod loader por completo
enabled = 1

; 0 não grava o modloader.log
log     = 1

; 1 registra TODOS os arquivos que o jogo abre (útil para descobrir caminhos)
trace   = 0

; 0 desliga só a substituição de vídeos (Bink nos Obscure, .ogv no Final Exam)
videos  = 1

; 0 desliga só as texturas soltas .png/.tga/.bmp
textures = 1

; 1 liga a correção opcional de projeção Hor+ 16:9 (só Obscure 1/2)
widescreen = 0
```

O log é gravado em `~mods\modloader.log` (se não for possível escrever ali, cai
para `%LOCALAPPDATA%\ObscureModLoader\modloader.log`).

---

## Como editar os arquivos

Fluxo normal:

1. **Extrair** o arquivo ou pegar só um:
   - Obscure 2 (`datapack.hvp` tem ~885 MB):
     ```
     python tools\hvp.py list    "C:\...\Obscure2\datapack.hvp" "menus/"
     python tools\hvp.py extract "C:\...\Obscure2\datapack.hvp" pause_pc.xmc out\menus\pause_pc.xmc
     ```
   - Obscure 1 (zlib, `HV PackFile` big-endian):
     ```
     python tools\hvp1.py list    "C:\...\Obscure\datapack.hvp" "_levels/"
     python tools\hvp1.py extract "C:\...\Obscure\datapack.hvp" "_levels/a/a000/a000_npc.dip" out\a000_npc.dip
     ```
   - Ou use o [obscure-hvp](https://github.com/YouKnow-sys/obscure-hvp) para
     extrair um arquivo inteiro (`obscure-hvp extract datapack.hvp extracted`).
     Ele hoje cobre o formato do Obscure 2; para o Obscure 1 use o
     `tools/hvp1.py`.
   - Final Exam (HVP versão 5, `data.hvp` tem ~815 MB, entradas LZO ou raw):
     ```
     python tools\hvpfe.py info    "C:\...\Final Exam\data.hvp"
     python tools\hvpfe.py list    "C:\...\Final Exam\data.hvp" "common/shaders/"
     python tools\hvpfe.py extract "C:\...\Final Exam\data.hvp" common/shaders/glass.zfx out\glass.zfx
     ```
     O arquivo extraído já sai descomprimido — é ele que vai para a `~mods`.
2. **Editar** o arquivo.
3. **Copiar** para `~mods\<Nome do Mod>\<mesmo caminho>` — pronto, não precisa
   recompactar.

### Texturas soltas (`.png`, `.tga`, `.bmp`) — Obscure 1 e 2

O *Obscure Texture Tool* extrai cada textura de um `.dic`/`.dip` como
`<nome>.png` dentro de uma pasta com o nome do container. Jogue essa pasta
direto em `~mods` — não precisa reconstruir o container:

```
Obscure 2:
~mods\Meu Mod\datapack\texpc_pc\font_nonserif12.png
~mods\Meu Mod\texpc_pc\font_nonserif12.png            <- também vale
~mods\Meu Mod\levels\a\a000\lvl_pc\parede.png

Obscure 1:
~mods\Meu Mod\_levels\a\a000\a000_npc\bark01.png
~mods\Meu Mod\a000_npc\bark01.png                     <- também vale
```

Regras:

- o nome da pasta (sem extensão) é o container: `texpc_pc\` → `texpc_pc.dic`,
  `_levels\a\a000\a000_npc\` → `_levels\a\a000\a000_npc.dip`;
- **Obscure 2:** só pastas terminadas em `_pc` (ou `texpc`) são tratadas como
  pacote de textura. **Obscure 1:** qualquer pasta é tratada como pacote de
  textura;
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

> O **Final Exam** não usa `.dic`/`.dip`: as texturas dele são dicionários
> `.hvt`. Dá para aplicar uma imagem solta do mesmo jeito — veja a seção
> seguinte — ou substituir o arquivo `.hvt` inteiro, que continua valendo como
> textura base.

### Texturas soltas — Final Exam (`.hvt`)

O Final Exam guarda cada textura em um `.hvt` dentro do `data.hvp`. Coloque uma
imagem com o **mesmo caminho e nome** do `.hvt`, mudando só a extensão, e o
loader reconstrói o mip 0 em memória:

```
~mods\MenuBackgroundAndTitle\data\common\ui\menu\textures_hd\background.png
~mods\MenuBackgroundAndTitle\data\common\ui\menu\textures_hd\title.png
```

Essas duas imagens substituem `common\ui\menu\textures_hd\background.hvt` e
`...\title.hvt`. O prefixo `data\` é opcional (as duas formas funcionam), e a
imagem pode ficar em `textures\` se for essa a variante que o jogo carrega.

Regras:

- o `.hvt` pode vir do mod (arquivo inteiro) ou do `data.hvp`; o loader lê,
  substitui **só o mip 0** e mantém o cabeçalho e os outros mips intactos;
- a imagem pode ter qualquer tamanho: é redimensionada para o tamanho do `.hvt`;
- formatos de pixel do `.hvt` suportados: **BGRA**, **BGRX**, **DXT1** (`1TXD`)
  e **DXT5** (`5TXD`);
- formatos de imagem são os mesmos: PNG (8 bits, inclusive paleta e cinza), TGA
  (24/32 bpp, com ou sem RLE) e BMP (24/32 bpp sem compressão);
- a textura reconstruída mantém o caminho e o nome originais em
  `~mods\modloader_cache\<crc>\data\common\...\nome.hvt`, porque o Final Exam
  identifica a textura por esse caminho; o `.hvp` nunca é alterado. O log lista
  cada textura reconstruída.

Se o jogo estiver configurado para carregar as variantes não-HD, coloque imagens
nas duas pastas (`textures\` e `textures_hd\`) — cada uma substitui só o seu
`.hvt`.

### Vídeos

**Obscure 1/2 (`.bik`)** — são abertos por handle, então só o nome do arquivo
importa (a pasta é ignorada). O Obscure 2 guarda em `kines/videospc`; o Obscure 1
em `_videopc`:

```
Obscure 2:
~mods\Meu Mod\kinepack\kines\videospc\menu.bik
~mods\Meu Mod\kines\videospc\menu.bik        <- também vale (sem o "kinepack\")

Obscure 1:
~mods\Meu Mod\_videopc\cin01.bik
```

Para descobrir quais existem:

```
python tools\hvp.py  list "C:\...\Obscure2\kinepack.hvp" "kines/videospc"
python tools\hvp1.py list "C:\...\Obscure\kinepack.hvp"  "_videopc/"
```

O vídeo precisa ser **Bink 1** (`BIKi`/`BIKb` no começo do arquivo), que é o
formato do jogo — os `.bik` da versão Wii, por exemplo, funcionam.

**Final Exam (`.ogv`)** — os vídeos são arquivos `.ogv` comuns dentro do
`data.hvp` e são abertos pelo caminho normal, então o hook do Bink nem é usado.
Substitua como qualquer outro arquivo:

```
~mods\Meu Mod\common\videos\dash.ogv
```

Liste com `python tools\hvpfe.py list "C:\...\Final Exam\data.hvp" common/videos/`.
O arquivo precisa ser um `.ogv` Theora (o formato do motor).

---

## Como funciona (técnico)

Os executáveis importam **apenas** `DirectInput8Create` de `DINPUT8.dll` (e
`_BinkOpen@8` de `binkw32.dll` nos jogos Obscure), então o proxy é trivial e não
precisa de `.ini` nem launcher.

No carregamento do DLL, o loader escolhe o perfil pelo nome do executável
(`Obscure.exe` → Obscure 1, `Obscure2.exe` → Obscure 2, `final_exam.exe` →
Final Exam). **Qualquer outro host é ignorado**: o loader fica inerte, sem hooks
e sem log.

Depois ele:

1. varre `~mods` e monta um índice `caminho interno -> arquivo` (cada subpasta é
   um mod; conflitos são resolvidos pelo último em ordem alfabética);
2. instala um *inline hook* na função de abertura de arquivo do motor:

   | Jogo       | Executável       | Endereço do hook | Prólogo copiado                        |
   |------------|------------------|:----------------:|----------------------------------------|
   | Obscure 1  | `Obscure.exe`    | `0x00570410` (varejo: `0x0053DF70`) | `55 8B EC 6A FF` (5 bytes, Steam) ou `64 A1 00 00 00 00 6A FF` (8 bytes, varejo/GOG) |
   | Obscure 2  | `Obscure2.exe`   | `0x005935E0` (varejo: `0x00572760`) | `55 8B EC 6A FF` (5 bytes, Steam) ou `64 A1 00 00 00 00 6A FF` (8 bytes, varejo) |
   | Final Exam | `final_exam.exe` | `0x00C505F0` (demo: `0x00C4F0D0`) | `55 8B EC 81 EC 08 01 00 00` (9 bytes) |

   A versão de varejo russo (1C)/GOG do Obscure 1 foi compilada sem frame pointer e
   coloca o código na seção `.sforce`/`.sforce3`; o loader valida os dois
   prólogos e procura a própria assinatura nessa seção.

   A **versão de varejo do Obscure 2 da R.G. Mechanics** também foi compilada
   sem frame pointer. Ela usa `SIG_OBSCURE2_NOFP` e resolve para `0x00572760`;
   a `.text` não é empacotada, então a primeira tentativa de instalação já
   funciona.

   A **demo americana** é empacotada com StarForce: o código só bate com
   `SIG_OBSCURE1_NOFP` depois que o packer descompacta o executável, o que
   acontece após o `DllMain`. Por isso o loader tenta de novo a partir de
   `DirectInput8Create`; na demo o endereço encontrado é `0x00538410`.

   A **demo da Steam do Final Exam** é empacotada com SteamStub e usa a mesma
   nova tentativa. Depois da descriptografia, a fábrica fica em `0x00C4F0D0`; o
   jogo completo usa `0x00C505F0`. As duas builds só diferem no operando
   absoluto do buffer de caminho (`push imm32`), que o `SIG_FINAL_EXAM` mascara,
   então a mesma DLL cobre as duas.

Para cada abertura de **leitura**:

1. o caminho é normalizado para a chave interna (`data\menus\pause_pc.xmc` →
   `menus\pause_pc.xmc`);
2. se a chave existir no índice, o ponteiro do caminho é trocado pelo caminho
   absoluto do arquivo do mod;
3. o motor não acha essa chave na árvore de diretórios dos `.hvp` e abre o
   arquivo do mod com `CreateFileA`.

O Obscure 1/2 chama `CZFile::Open` com o caminho na pilha e `mode == 1` para
leitura. A fábrica de arquivos do Final Exam (`0x00C505F0`, ou `0x00C4F0D0` na
demo da Steam) recebe o caminho em `eax`, o tipo de abertura (`1` = arquivo) e
uma máscara de flags na pilha; `flags & 1` marca abertura de
escrita/leitura-escrita, então só leituras (`kind == 1`, `flags & 1 == 0`) são
substituídas. O caminho chega ao `CreateFileA` pelo leitor físico
(`FUN_00C60DF0`, flags 4) ou pelo leitor com buffer (`FUN_00C61420`, flags 2) —
um caminho absoluto funciona nos dois.

A base de imagem é lida do PE carregado (não é presumida como `0x400000`), e a
RVA é subtraída com verificação de overflow. Se o endereço fixo não bater com o
prólogo do jogo, o loader varre a `.text` com uma assinatura mascarada por jogo
(única em cada executável) e usa o endereço encontrado.

Tudo é feito com um trampolim + thunk gerados em memória; os bytes originais do
jogo nunca são gravados em disco. O índice é montado uma vez por execução —
adicione/remova mods e reinicie o jogo.

### Formatos dos arquivos

| Jogo       | Formato                                                                    |
|------------|----------------------------------------------------------------------------|
| Obscure 1  | `HV PackFile\0`, **big-endian**, árvore com nomes, **zlib**                 |
| Obscure 2  | diretório little-endian indexado por CRC, payload raw ou **LZO1X**           |
| Final Exam | versão 5 (magic LE `00 00 05 00`): blob de nomes + entradas de 28 bytes, raw ou **LZO1X**, diretórios como kind 4 |

No Obscure 1 o tamanho do diretório no cabeçalho é relativo ao fim do cabeçalho
(+ 8 bytes de checksums quando a versão menor é 1). O loader monta um mapa de
caminhos em minúsculas e descomprime com o backend Rust do `flate2`.
O `tools/hvpfe.py` implementa a caminhada do diretório do Final Exam (a entrada
raiz é um diretório; cada filho aponta para o índice do primeiro filho).

### Hook de vídeo (`.bik`, só nos Obscure)

Vídeo não passa pelo `CZFile::Open`: o motor abre `KINEPACK.HVP`, posiciona o
arquivo na entrada do vídeo e chama `BinkOpen(handle, 0x804000)`. Por isso o mod
loader também patcheia a IAT de `binkw32.dll!BinkOpen`:

1. no início, lê o diretório do `kinepack.hvp` e monta `offset do arquivo ->
   CRC32 do nome base` (o Obscure 2 indexa por CRC32 do nome em minúsculas; o
   Obscure 1 indexa por nome, e o loader converte para o mesmo CRC32);
2. quando o Bink recebe um *handle*, o loader pergunta a posição atual
   (`SetFilePointer(..., FILE_CURRENT)`) e descobre qual `.bik` é;
3. se algum mod tiver esse `.bik`, o Bink é chamado com o **caminho** do arquivo
   do mod em vez do handle do `.hvp`. Só o bit de handle (`0x800000`) é limpo: o
   bit `0x4000` significa "mantenha a lista de faixas de áudio escolhida por
   `BinkSetSoundTrack`", e removê-lo fazia o Bink voltar para a faixa de id 0,
   que não casa com nada e deixava o vídeo do mod mudo.

Se nada casar, o handle original é repassado — o vídeo do arquivo toca normal.
Com `videos = 0` o hook do Bink nem é instalado.

A IAT reconstruída pelo StarForce na demo americana não tem tabela de nomes
(`OriginalFirstThunk == 0`), então o loader também localiza o slot comparando
com o endereço retornado por `GetProcAddress(binkw32.dll, "BinkOpen")`.

### Correção de widescreen (Obscure, opcional)

Com `widescreen = 1`, o loader primeiro tenta a correção nativa do motor. A Steam
e o executável de varejo (compartilhado por R.G. Mechanics e GOG) do Obscure 1
são reconhecidos, cada um com sua lista de pontos verificada byte a byte; só
depois de bater tudo os patches são gravados na memória. A Steam usa quatro
pontos: libera o quadro 3D interno para o back buffer, trava o FOV vertical em
4/3, recalcula o FOV horizontal a partir do aspecto real (esse valor também
alimenta o frustum de culling) e mantém os FMVs 4:3 em 4:3. A de varejo usa três
pontos (o quadro dela já é de largura total): o multiply do FOV vertical, o FOV
horizontal e o blit do FMV. As duas builds montam as caves de FOV horizontal e
FMV na inicialização numa página de `VirtualAlloc` (`0x60000000` quando livre,
senão o primeiro endereço alcançável), com os endereços originais codificados
como RVAs relativos ao módulo; nada é gravado em padding executável. A cave de
FOV horizontal da Steam devolve os dois valores que o `fld 0.5` original deixava
para a cauda, e a de varejo devolve `H'/2`; as duas calculam
`H' = 2*atan(tan(H/2) * 0.75 * width/height)`. A cave do FMV encolhe o retângulo
dos vídeos 4:3 para um 4:3 centralizado (`W' = (bottom - top) * 4/3`), deixando
as faixas laterais pretas. Na Steam a cave também reconhece a classe de filme
`[esi+4] == 0x3c` do motor (a abertura `mrs.bik`): o motor calcula para ela uma
faixa 16:9 centralizada dentro do quadro 4:3, então no back buffer 16:9 liberado
a cave alarga esse caso para o quadro inteiro em vez de pillar-boxar. A cave do
FOV horizontal checa o ponteiro do renderer e a altura
do quadro e volta ao valor 4:3 original quando o motor ainda não está pronto.
A build Steam do Obscure 2 tem um perfil de quatro
pontos que segue a mesma semântica do motor: libera o quadro, trava o FOV
vertical em 4/3, recalcula o FOV horizontal e o frustum de culling, e escala o
HUD pela altura do viewport para ficar no tamanho 4:3; usa a mesma abordagem de
caves em tempo de execução. A build de varejo do Obscure 2 da R.G. Mechanics usa
um perfil de dois pontos: verifica o construtor da projeção e o carregamento da
escala horizontal, depois redireciona o numerador de `m[0]` para um float em
tempo de execução, `(height/width) * 4/3`. O motor deixa de compensar o quadro
4:3 e a imagem anamórfica chega ao back buffer com pixels quadrados; o FOV
vertical e as camadas 2D não mudam.
Nada é gravado em disco; os patches só existem no processo em
execução. Se nenhum perfil bater, o patch nativo é ignorado e o hook genérico de
projeção é instalado no lugar. Numa build Direct3D 9 o hook patcheia o import de
`Direct3DCreate9` (módulo principal ou wrapper `d3d8to9`). Numa build Direct3D 8
nativa ele patcheia o `Direct3DCreate8` dentro do `d3d8.dll` na memória, então a
build de varejo russa (CD da 1C) também é alcançada. A demo americana recebe o
hook; o motor dela nunca manda uma projeção por ele, então a imagem Hor+ nativa
continua igual.

O hook de reserva patcheia a entrada da IAT do módulo principal para
`d3d9.dll!Direct3DCreate9` ou, numa build Direct3D 8 nativa, os primeiros bytes
de `d3d8.dll!Direct3DCreate8` (um salto para um trampolim em tempo de execução;
os executáveis empacotados podem reconstruir a tabela de imports, então a IAT
não serve ali). Depois patcheia `IDirect3D9::CreateDevice`
(`IDirect3D8::CreateDevice`), `SetTransform` e `SetViewport` na vtable do objeto
retornado. Toda matriz `D3DTS_PROJECTION` é copiada e tem a escala horizontal
trocada para `m[5] / aspect` (Hor+); a escala vertical não muda. Projeções
ortográficas (`m[15] != 0`), matrizes não finitas e a matriz do chamador ficam
intocadas. O aspecto vem de `GetViewport`, com o back buffer e a janela de foco
como alternativas. Um viewport 4:3 centralizado de altura cheia é alargado até o
back buffer e a projeção atual é reaplicada.

O hook só muda o que a GPU desenha: o motor continua fazendo culling contra o
próprio campo de visão, então objetos que só apareceriam nas faixas laterais
podem ser descartados até o jogador se aproximar. Por isso a correção nativa
acima é preferida no Obscure 1 — ela também acerta o frustum de culling. O hook
continua sendo o reserva para outras builds Direct3D 9 e para as builds
Direct3D 8 nativas (varejo russo), onde
dá uma imagem Hor+ correta mas mantém essa limitação de culling. O Final Exam é
ignorado: a projeção do mundo dele já é um valor Hor+ fixo de 16:9, então não há
nada a corrigir.

No Obscure 2 Steam a correção no nível do motor faz o mundo e os menus
preencherem a tela com uma imagem Hor+ correta, e o HUD fica no tamanho 4:3
original. As cutscenes são vídeos Bink 16:9 independentes, tocados por um player
de vídeo separado, então o patch não mexe nelas: já preenchem a tela antes da
correção e mantêm a resolução nativa de 512x288 (um `.bik` de resolução maior em
`~mods` seria o caminho para melhorá-las).

No Obscure 2 de varejo o construtor da projeção fica intacto e só o numerador da
escala horizontal é redirecionado: o mundo chega ao back buffer com pixels
quadrados em qualquer aspecto (a 4:3 o fator é 1.0, restaurando a imagem
original), enquanto o HUD/menus 4:3 e as cutscenes Bink continuam exatamente
como antes.

### Texturas soltas (`.dic`/`.dip`)

O motor abre o container pelo caminho normal (`data\texpc_pc.dic`), então não é
preciso um hook novo. Antes da busca normal, o loader:

1. vê se a chave é um `.dic`/`.dip` e se existe uma pasta de texturas soltas
   correspondente (ex.: `texpc_pc\`);
2. pega os bytes do container: do mod (se ele também trouxe o container) ou do
   `.hvp` do jogo (descomprimindo LZO1X ou zlib quando necessário);
3. percorre a lista de texturas do container e, para cada imagem solta com o
   mesmo nome, codifica o **mip 0** no formato original (BGRA8, RGB565 ou
   A1R5G5B5), redimensionando se preciso;
4. grava o container resultante em `~mods\.cache\<crc>.dic` e entrega esse
   caminho ao motor (a busca no `.hvp` falha e o `_fopen` abre o cache).

O formato é `u32 count` seguido de, por textura, nome + dimensões + formato +
tamanho/dados de cada mip. `.dic` é big-endian; `.dip` é little-endian (com um
`u32` extra no começo). Só o mip 0 muda, então o tamanho do container é
preservado. Os dois jogos usam o mesmo parser em `src/texture.rs`.

### Texturas soltas (`.hvt`, Final Exam)

Mesma ideia, uma textura por arquivo. Antes da busca normal, o loader:

1. vê se a chave é um `.hvt` e se existe uma imagem solta mapeada para ela
   (`...\nome.png`/`.tga`/`.bmp` → `...\nome.hvt`);
2. pega os bytes do `.hvt` do mod (arquivo inteiro) ou do `data.hvp` (raw ou
   LZO1X);
3. codifica o **mip 0** no formato original (BGRA, BGRX, DXT1 ou DXT5),
   redimensionando a imagem para as dimensões guardadas;
4. grava o `.hvt` reconstruído em
   `~mods\modloader_cache\<crc>\data\<caminho original>` e entrega esse caminho ao
   motor. O caminho precisa manter o layout original
   `data\common\...\nome.hvt`: o Final Exam deduz a identidade da textura a
   partir dele e mostra um placeholder de debug se só o nome do CRC for usado.
   `modloader_cache` é ignorada pela varredura de mods.

O `.hvt` é um arquivo em blocos: cabeçalho de 64 bytes (`"HVI "`, formato,
dimensões, contagem de mips), um bloco `DATA` por mip (`u32 tamanho`, `"DATA"`,
índice, zero, tamanho dos dados, pixels) e um trailer `END\0`. Só os dados do
primeiro bloco são regravados, então todos os offsets e o tamanho do arquivo
continuam iguais. O `src/hvt.rs` implementa o parser e o encoder DXT1/DXT5.

### Compatibilidade

O hook valida o prólogo do jogo (`55 8B EC 6A FF` nas versões Steam,
`64 A1 00 00 00 00 6A FF` nas versões de varejo/GOG/R.G. Mechanics do
Obscure 1/2 e `55 8B EC 81 EC 08 01 00 00` no Final Exam) antes de patch. Se o
Steam atualizar um executável e o endereço mudar, o loader tenta primeiro a
assinatura daquele jogo (o Obscure 1 tem uma para a versão Steam e outra para a
de varejo/GOG; o Obscure 2 tem uma para a Steam e outra para a de varejo da
R.G. Mechanics). Se nenhuma funcionar, o log mostra:

```
hook      : FAILED (prologue mismatch or alloc failure)
```

e o jogo roda normalmente, só sem mods. Nesse caso é preciso reencontrar a
função de abertura e atualizar `hook_va()` / `signature()` / `prologue()` em
`src/lib.rs`.

A demo americana é um caso à parte: o StarForce esconde o código real durante o
`DllMain`, então a primeira tentativa de instalação falha de propósito e é
repetida no `DirectInput8Create`. O log então mostra a linha normal
`hook : installed` com `hook_target: 0x00538410`; não há configuração extra.

A demo da Steam do Final Exam também é empacotada (SteamStub): a primeira
tentativa falha enquanto a `.text` está criptografada e é repetida do mesmo
jeito. O log mostra `hook_target: 0x00C4F0D0`; o jogo completo mostra
`0x00C505F0`.

A versão chinesa de varejo usa o mesmo mecanismo de retry: o SafeDisc
descompacta o `Obscure.exe` durante o boot, então a primeira tentativa falha e a
segunda (no `DirectInput8Create`) encontra `hook_target: 0x0053D170`. Não é
preciso assinatura nova. No Windows XP também é necessário o `xpcompat.dll`,
porque o runtime moderno do Rust pede `FindFirstFileExW` com `FindExInfoBasic`,
que o XP rejeita com `ERROR_INVALID_PARAMETER`; o shim cai para
`FindExInfoStandard` para que a `~mods` seja lida corretamente.

Executáveis desconhecidos são ignorados de propósito: a DLL só age quando o host
é `Obscure.exe`, `Obscure2.exe` ou `final_exam.exe`, então colocá-la ao lado de
outro jogo não faz nada.

---

## Limitações

- Só é possível **substituir** arquivos que o jogo pede. Não é possível
  adicionar conteúdo novo que o motor não referencie.
- Arquivos abertos por outros meios (Steam, saves, `options.xml`) não são
  interceptados.
- O índice é montado no início da execução: **reinicie o jogo** depois de
  adicionar ou remover mods.
- Os vídeos usam a posição do `KINEPACK.HVP` para serem identificados; se um dia
  o jogo abrir vídeo de outro `.hvp`, o hook precisa ser estendido. Isso vale só
  para o hook de `.bik` dos Obscure — os `.ogv` do Final Exam passam pelo hook
  de caminho normal. A versão chinesa de varejo guarda as cutscenes no
  `datapack.hvp`, então overrides de `.bik` não estão disponíveis nela.
- Texturas soltas só substituem o **mip 0**; os mips menores continuam os
  originais (é o mesmo comportamento da ferramenta). Como o tamanho do mip 0 é
  fixo, a imagem é redimensionada para as dimensões originais.
- **Obscure 2:** só pastas terminadas em `_pc` (ou `texpc`) são reconhecidas como
  pacote de textura. Um container com outro nome precisa ser enviado inteiro
  (`.dic`). O Obscure 1 aceita qualquer pasta de container.
- O container reconstruído (`.dic`/`.dip`) é gravado em `~mods\.cache\` e o
  `.hvt` em `~mods\modloader_cache\`, na primeira vez que o jogo o abre; se você
  editar a imagem, reinicie o jogo (o cache é regravado).
- **Final Exam:** cada imagem solta substitui exatamente um `.hvt` (mesma pasta
  e nome). Só o **mip 0** é trocado, com as dimensões e o formato originais;
  formatos de `.hvt` diferentes de BGRA/BGRX/DXT1/DXT5 são ignorados e
  registrados no log.
- **Final Exam:** só aberturas de leitura (`kind == 1`, `flags & 1 == 0`) são
  redirecionadas; aberturas de escrita/leitura-escrita mantêm o caminho original.
  Os assets são carregados de forma preguiçosa, então um log completo com
  `trace = 1` só aparece depois do boot (longo) do jogo.
- **Widescreen:** a correção nativa do motor é aplicada nas builds da Steam e
  de varejo (R.G. Mechanics/GOG) do Obscure 1, na build Steam do Obscure 2 e na
  build anamórfica de varejo do Obscure 2 (VFOV 4:3, HFOV largo que também
  corrige o culling; nas builds da Steam o quadro interno também é liberado; no
  varejo do Obscure 2 o quadro vira pixel quadrado sem mexer no VFOV), dando uma
  imagem realmente de largura total.
  No Obscure 1 o HUD, os ícones de itens e os marcadores de itens do cenário
  mantêm o tamanho normal e não são cortados, e os vídeos pré-renderizados 4:3
  ficam em 4:3 enquanto a abertura `mrs.bik` da Steam preenche a tela; no
  Obscure 2 o HUD fica no tamanho 4:3 de referência, enquanto as
  cutscenes são vídeos 16:9 separados que o patch não altera. Outras builds
  caem no hook de projeção/viewport (IAT do Direct3D 9 ou o hook nativo de
  `Direct3DCreate8` no Direct3D 8), com a ressalva de culling do hook. A demo
  americana já renderiza Hor+ e o único efeito da opção é reposicionar o HUD de
  itens, que de outra forma fica cortado embaixo (veja a seção de widescreen).

---

## Estrutura do projeto

```
src/lib.rs          implementação (perfis por jogo, varredura dos mods + hooks + proxy dinput8)
src/hvt.rs          .hvt do Final Exam: parse + encode do mip 0 (BGRA/BGRX/DXT1/DXT5)
src/texture.rs      containers .dic/.dip: parse, mip 0, PNG/TGA/BMP, LZO1X
src/widescreen.rs   correção opcional 16:9 Hor+: patches nativos (caves em runtime no Obscure 1 e no Obscure 2) + hook D3D9/D3D8 reserva + deslocamento do HUD do Obscure 1
Cargo.toml
ObscureModLoader.exe  instalador gráfico do Windows (não usa .cmd)
gui/Installer.cs      código da interface (C# WinForms)
gui/app.manifest      manifesto do Windows (DPI, sem forçar UAC)
gui/app.ico           ícone do EXE
gui/default.png       fundo do instalador quando nenhum jogo foi escolhido
gui/obscure.png       fundo do instalador para o Obscure 1
gui/background.jpg    fundo do instalador para o Obscure 2
gui/finalexam.png     fundo do instalador para o Final Exam
gui/icon.png          ícone usado nos diálogos do Linux
docs/gui.png          print do instalador usado neste README
install.ps1         instalador por linha de comando (Windows)
uninstall.ps1       desinstalador por linha de comando (Windows)
install.sh          instalador do Linux (Proton/Wine)
uninstall.sh        desinstalador do Linux
install-gui.sh      instalador gráfico do Linux (zenity/kdialog)
build.sh            compila cross para Windows 32-bit (Linux, mingw-w64)
dist/dinput8.dll    DLL pronta para Vista ou mais novo (não precisa compilar)
dist/dinput8_xp.dll DLL pronta compatível com XP (varejo chinês / SafeDisc)
dist/xpcompat.dll   shim de XP exigido pela dinput8_xp.dll
dist/d3d8.dll       wrapper d3d8to9 para a build de varejo Direct3D 8 do Obscure 1
dist/d3d8to9-LICENSE.txt  licença BSD 2-Clause do d3d8to9
xpcompat/xpcompat.c fonte do shim de XP (sem CRT, encaminha para KERNEL32)
tools/build_xp.ps1  gera dist/dinput8_xp.dll + dist/xpcompat.dll
tools/patch_xp_imports.py  redireciona os imports de KERNEL32 da DLL para o xpcompat
tools/make_xpcompat_def.py gera o xpcompat.def a partir da DLL compilada
tools/hvp.py        leitor de .hvp do Obscure 2 + descompressor LZO1X
tools/hvp1.py       leitor de .hvp do Obscure 1 + zlib (list/extract/dump/info)
tools/hvpfe.py      leitor de .hvp do Final Exam (v5) + LZO1X (info/list/extract/dump)
tools/parse_hvp.py  inspeção crua do cabeçalho de um .hvp
tools/imports.py    dump da tabela de imports de um PE
tools/exports.py    dump da tabela de exports de um PE
tools/build-gui.ps1 gera o ObscureModLoader.exe (usa o csc do .NET Framework)
tools/detect-game.ps1 / detect-game.sh  acham Obscure 1 / Obscure 2 / Final Exam (jogo completo ou demo) (Steam, GOG etc.)
tools/make_release.ps1     gera o ZIP de release (Windows + Linux)
```

O loader é uma DLL com três perfis de jogo; o instalador gráfico detecta os
três e troca o papel de parede de acordo: `default.png` quando nenhum jogo foi
escolhido, `obscure.png` para o Obscure 1, `background.jpg` para o Obscure 2 e
`finalexam.png` para o Final Exam. Todos os assets do jogo continuam propriedade
dos seus donos.

Build manual (Windows):

```powershell
rustup target add i686-pc-windows-msvc
cargo build --release --target i686-pc-windows-msvc
```

Build para Windows XP (CRT estático + shim xpcompat; precisa do MSVC Build Tools
e de Python com `pefile`):

```powershell
.\tools\build_xp.ps1
```

Build manual (Linux, cross-compile):

```bash
sudo apt install mingw-w64
rustup target add i686-pc-windows-gnu
./build.sh
```
