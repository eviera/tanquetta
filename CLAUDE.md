# Tanquetta

Juego de tanques en 3D (Segunda Guerra Mundial y posteriores), en Rust, en la línea de World of Tanks,
pero con la **balística y el blindaje simulados en serio**. Tiene que correr bien en macOS (M5 Pro) y en
Windows (RTX 3090).

**Estado: fases 0 a 8, el pueblo (fase 11), el Tiger, el comandante, los enemigos que disparan, los binoculares y las averías aprobados por Emi.** Falta que pruebe el daño por choque y el recuadro de averías. Se juega de principio a fin: dos Sherman
pasean y dos están quietos, si te descubren te tiran, y se gana al dejar fuera de combate a los cuatro o se pierde si te destruyen. Actualizar este párrafo y las casillas de la sección 10 al avanzar.

## 1. Reglas de trabajo

- Al terminar cada fase: commit, push y **frenar** hasta que Emi la revise y dé el visto bueno.
- Comunicación, documentación y comentarios en español argentino. Identificadores de código en inglés.
- Prioridad ante un conflicto: **física balística > jugabilidad > gráficos > cantidad de contenido**.
- **Todo texto del juego y del editor va en inglés y en español**, con `lang.of(("Range", "Distancia"))`. Los dos arrancan en inglés.
- Unidades SI en todo el código: metros, kilogramos, segundos, radianes. 1 unidad de Bevy = 1 m.
  Los milímetros de blindaje y los grados aparecen solo en archivos de datos y en la interfaz.
- Ejes: +X este, +Y arriba, −Z norte. Hacen falta fijos para el viento y Coriolis.
- Ningún dato histórico va escrito en el código: vive en `assets/data/*.ron`, con su fuente en un comentario.
- Un dato estimado se marca `ESTIMADO`. No presentar como histórico algo que no tiene fuente.
- Todo asset externo se registra en `assets/CREDITS.md` (origen, autor, licencia). Solo CC0 o CC-BY.
- Nada específico de una plataforma sin alternativa en la otra. Lo exclusivo de NVIDIA va detrás de una feature.
- Bevy cambia mucho entre versiones: consultar docs.rs o los ejemplos del tag `v0.20.1`, no la memoria.
- **Por ahora se trabaja solo para la Mac.** La revisión automática en Windows está en pausa hasta que Emi la pida; igual
  se evita escribir código que no pueda funcionar allá.

## 2. Alcance de la primera demo

El jugador maneja un **Panzer II Ausf. C** del Afrika Korps contra **4 Sherman M4A1** estadounidenses
(2 fijos y 2 en movimiento) en un desierto del norte de África.

En la primera demo solo disparaba el Panzer II y los Sherman eran blancos: 2 quietos y 2 que se mueven por el terreno
de manera más o menos aleatoria. Desde el pedido siguiente, los enemigos también disparan.

Pedido explícitamente:

- Cámara en tercera persona estilo GTA, que gira con el jugador.
- Teclado (W A S D para manejar, flechas para la cámara) y control de Xbox One, en macOS y en Windows.
- Munición seleccionable: perforante y explosiva, según la dotación real del Panzer II.
- Ametralladora con botón propio.
- Daño según munición, punto de impacto y blindaje de cada zona (frente, costado, orugas, etc.).
- Mira con zoom que reproduce la del Panzer II original.
- Proyectil visible, en trayectoria balística real, con la arquitectura lista para clima y Coriolis.
- Barra de daño sobre el Sherman, de verde a rojo, que aparece solo al acertarle y después se desvanece.
- Al agotarse la barra, el tanque explota o queda fuera de combate (preferentemente, explota).
- Sonido realista: motor y orugas de todos los tanques, y disparos distintos según arma y munición.

**Después de la demo, pedido por Emi:** el jugador puede manejar cualquier tanque y los enemigos pueden ser cualquiera; se elige en el
editor. Hay cuatro: Panzer II, Tiger, Sherman y Abrams M1A2 (los dos últimos agregados, Abrams y Tiger, a pedido de Emi). **La partida
inicial (`maps/sidi-bou-zid.ron`) se juega con el Tiger**; las pruebas y `demo.ron` siguen con el Panzer II. `maps/sidi-bou-zid-sherman.ron` y `sidi-bou-zid-abrams.ron` son para
probarlos. **Los enemigos disparan si descubren al jugador**, con cinco niveles de tripulación, y uno que no pelea, que se eligen en el editor (sección 9).

Fuera de alcance: multijugador, progresión, aviación, menús elaborados. La infantería quedó anotada para después (sección 10).

**Ambientación:** Túnez, febrero de 1943, mapa ficticio inspirado en la zona de Sidi Bou Zid. Es donde la
10.ª y la 21.ª División Panzer enfrentaron a los Sherman de la 1.ª División Blindada estadounidense, así
que el cruce es verosímil. En esa fecha el Panzer II ya era un vehículo de reconocimiento.

## 3. Tecnología

| Tema | Elección | Motivo |
|---|---|---|
| Motor | **Bevy 0.20.1** | Metal en Mac, Vulkan/DX12 en Windows. PBR, atmósfera, niebla volumétrica, TAA, SSAO y sombras de contacto incluidos |
| Física de vehículos | **avian3d 0.8** | Nativo de ECS, soporta Bevy 0.20. Colisiones y consultas de rayos |
| Balística y blindaje | **Crates propios, sin Bevy** | Es el corazón del juego: `f64`, determinista, testeable sin abrir una ventana |
| Entrada | La de Bevy | Toda la asignación de botones está en `controls.rs`; con tan pocas acciones no hace falta otro plugin |
| Partículas | Propias, en `particles.rs` | Con luz del sol y sombra propia. Cuatro tanques ardiendo no cuestan nada medible |
| Audio | `bevy_audio` solo como salida, con mezcladora propia | Sus reproductores dejan chasquidos al cambiar el tono |
| Editor de mapas | **eframe 0.38.1** y **rfd 0.18** | Ventana propia sin Bevy, que abre al instante. rfd da los diálogos de abrir y guardar del sistema |
| Depuración | **bevy_egui 0.43**, solo en desarrollo | Paneles de trayectoria, blindaje y rendimiento |
| Modelado | **Blender 5.3** con scripts Python | Adapta modelos CC-BY y los exporta a glTF de forma reproducible |

Alternativas descartadas: `wgpu` directo (habría que escribir un motor entero) y Fyrox (ecosistema más
chico). `bevy_rapier3d` 0.37 es el plan B si Avian falla con las orugas.

### Gráficos

- **Base común, rasterizada:** cascadas de sombras, atmósfera física, exposición automática, SSAO, sombras
  de contacto (solo en `ultra`), TAA, bloom, polvo y humo iluminados por el sol, y mallas propias para impactos y huellas.
- **Solari (path tracing) no es la base.** Bevy 0.20 lo corre en Mac, pero sin reductor de ruido incluido.
  Queda como experimento posterior para la 3090.
- **DLSS:** feature opcional `dlss`, solo Windows + NVIDIA. Requiere instalar el SDK.
- **Niveles `medio`, `alto` y `ultra`** (`graphics.rs`, `assets/data/graphics.ron`): se cambian con G y se recuerdan en la carpeta de
  preferencias del sistema. `medio` dibuja la escena al 70 % de la resolución y la agranda; los indicadores van siempre nítidos.

Objetivos de rendimiento (a confirmar midiendo): Mac 60 fps en `alto` con escala de render ajustable;
RTX 3090 a 1440p, 100 fps o más en `ultra`. Medido en la Mac con la escena
actual, en ventana a 2704 × 1634: unos 100 fps en `medio`, 60 a 70 en `alto` y 50 en `ultra`. **Desde la Mac no se puede probar la 3090:** cuando
se retome Windows, el CI verifica que compile, pero rendimiento y aspecto los tiene que confirmar Emi en su PC.

## 4. Estructura prevista

```
crates/ballistics/   Trayectorias, atmósfera, arrastre, tablas de tiro. Sin Bevy.
crates/armor/        Perforación, rebote, esquirlas, módulos y tripulación. Sin Bevy.
crates/common/       Idioma y preferencias que se recuerdan. Sin Bevy; lo usan el juego, el editor y los mapas.
crates/map/          Mapas: terreno, plantas, tanques y su archivo. Sin Bevy; lo usan el juego y el editor.
crates/editor/       Editor de mapas, un programa aparte.
crates/game/         Bevy: vehículos, cámara, entrada, IA, terreno, efectos, HUD, audio.
assets/data/         terrain.ron, tanks/*.ron, ammo/*.ron, armor/*.ron, maps/demo.ron, units.ron, crews.ron, graphics.ron
maps/                Mapas hechos con el editor, cada uno con su minimapa (.png) al lado
assets/              models/, textures/, audio/, shaders/, CREDITS.md
tools/               Scripts que generan modelos (blender/), texturas (textures/) y sonidos (audio/)
```

En `game`, un plugin de Bevy por sistema. La simulación corre en `FixedUpdate`; cámara, efectos e interfaz
en `Update`, con interpolación. Binarios pesados (`.glb`, texturas, audio) en Git LFS.

Comandos (válidos a partir de la fase 0):

```
cargo run -p game --features dev        # desarrollo, compila más rápido
cargo run -p game --release             # jugar
cargo run -p game --release -- --map nombre   # jugar un mapa de maps/ (o la ruta de un archivo); sin nombre, maps/sidi-bou-zid.ron
    # empieza en la presentación; --skip-menu va directo al mapa, y es lo que usa el editor
cargo run -p editor --release           # editor de mapas; opciones para capturas en main.rs, `scripted`
cargo run -p game --features dev -- --screenshot captura.png   # guarda una imagen de la escena y cierra
    # sin --view muestra lo que ve el jugador; repetible: --view objetivo,giro,inclinación,distancia (grados y metros; 0 = Panzer)
    # --drive acelerador,dirección,segundos maneja solo; --aim, --look y --fire apuntan y disparan; más opciones en capture.rs
    # --graphics nivel elige medio, alto o ultra; --switch veces aprieta la tecla G durante la carga
    # --sight distancia entra a la mira (0 = distancia estimada)
    # --doom objetivo,final destruye un tanque (0 explosión, 1 cook-off, 2 incendio, 3 sin tripulación; objetivo 9 = los cuatro)
    # --incoming le tira al jugador; --restart cuadros empieza de nuevo. Son mudas salvo con --sound
    # --menu empieza en la presentación (sin esto, directo al mapa) y --keys 300:ArrowDown,330:Enter aprieta teclas en esos cuadros
    # --truce deja a los enemigos sin ver al jugador; --break "motor,oruga izquierda" le rompe esas piezas al jugador
    # --lang en o es elige el idioma; --player Sherman (PanzerII, Tiger o Abrams) cambia el tanque del jugador
    # --sky hora,nubes,luna cambia el cielo del mapa (--sky 21.5,30,Full); --sun rumbo,altura,exposición mueve solo el sol
    # --record archivo guarda lo que saldría por los parlantes (f32 estéreo), para buscar chasquidos sin escuchar
    # RUST_LOG=warn,tanquetta=debug lista cada sonido con su distancia, volumen y retardo
cargo test --workspace                  # tests, incluye validación balística
cargo clippy --workspace --all-targets -- -D warnings
```

## 5. Datos históricos

### Panzer II Ausf. C (jugador)

8,9 t · Maybach HL62 de 140 CV · 40 km/h en ruta · caja de 6 marchas adelante y 1 atrás · 3 tripulantes
(comandante-artillero, conductor, cargador-radioperador) · 5 ruedas por lado con ballestas · ruedas motrices adelante.

| Blindaje (mm) | Frente | Costado | Atrás | Techo / piso |
|---|---|---|---|---|
| Torreta | 14,5 + 20 | 14,5 | 14,5 | 10 |
| Superestructura | 14,5 + 20 | 14,5 | 14,5 | 10 |
| Casco | 14,5 + 20 | 14,5 | 14,5 | 10 |
| Mantelete `ESTIMADO` | 14,5 | – | – | – |

Los 20 mm son las chapas atornilladas al frente desde mayo de 1940, que llevó cerca del 70 % de los tanques; nuestro
modelo las tiene. Son **dos placas**, no una de 34,5 mm: tratarlas por separado en la fase 4. Las fuentes dan entre 13 y
14,5 mm de base y no coinciden en techo y piso. Los ángulos de cada placa se definen al modelar el blindaje.

- **Cañón 2 cm KwK 30 L/55:** automático, **cargadores de 10 tiros**, unos 280 tiros/min, 180 proyectiles.
  Elevación de −9,5° a +20°.
- **Ametralladora: sí tenía.** MG 34 de 7,92 mm **coaxial**: va en la torreta junto al cañón y apunta con él,
  no en una torreta aparte. Unos 900 tiros/min, 2.250 cartuchos (otra fuente dice 2.550).
- **Torreta manual, a manivela:** gira lento. Velocidad de juego: 12°/s `ESTIMADO`.
- **Mira TZF 4/38:** monocular, **2,5 aumentos fijos**, campo de 25°, escala hasta 1.200 m.

### Munición del jugador

| Munición | Tipo | Masa | V₀ | Perforación a 30°, 100 / 500 m | Uso |
|---|---|---|---|---|---|
| Pzgr. 39 | Perforante maciza | 148 g | 780 m/s | 23 / 14 mm | General, blindaje liviano |
| Pzgr. 40 | Perforante, núcleo de tungsteno | 100 g | 1.050 m/s | 40 / 20 mm | Sherman, de cerca. Escasa |
| Sprgr. 39 | Explosiva trazadora | 115 g | 888 m/s | – (6,2 g de explosivo) | Ópticas, exteriores, blancos blandos |
| 7,92 mm SmK | Bala con núcleo de acero | 11,5 g | 785 m/s | ~10 mm a 100 m | Ópticas, comandante expuesto |

- La Sprgr. se autodestruye a los 5,5–6,5 s (unos 2.000 m).
- La trazadora de la Pzgr. 40 se apaga cerca de los 600 m; la de las perforantes de 148 g, cerca de los 1.000 m.
- La tabla de origen asigna trazadora a otras variantes de 148 g y no a la «Pzgr. 39». En el juego lleva
  trazadora para que el tiro se vea.
- Dotación propuesta: 9 cargadores de Pzgr. 39, 3 de Pzgr. 40 y 6 de Sprgr. `ESTIMADO`

### Tiger I Ausf. E, producción tardía

57 t · 8,45 × 3,70 × 2,89 m con el cañón · HL 230 de 700 CV, que no debía pasar de 2.600 rpm · 38 km/h en ruta y 24 `ESTIMADOS` en arena ·
5 tripulantes · torreta hidráulica, 19°/s · cañón de −8° a +15° · **gira en el lugar** · ocho ejes por lado, con las ruedas encimadas.

Emi pidió «la versión mejorcita»: el cañón y el blindaje son iguales en todos, pero el tardío tiene más motor, torreta tres veces más rápida
y mira de dos aumentos. En Sidi Bou Zid pelearon Tiger de los primeros (batallón 501): es una licencia.

Blindaje (mm): frente del casco 100, torreta 100, mantelete 120 (de 70 a 145), costado 80 arriba y 60 detrás de las ruedas, atrás 80, techo 25 y
el de la torreta 40. Casi todo vertical.

**Cañón KwK 36 L/56 de 88 mm** (`ammo/kwk_36.ron`), 92 proyectiles, de a uno: recarga de 7 s `ESTIMADA`. MG 34 coaxial. La de proa no está.

| Munición | Tipo | Masa | V₀ | Perforación a 30°, 500 / 2.000 m | Dotación `ESTIMADA` |
|---|---|---|---|---|---|
| 88 mm Pzgr. 39 | Perforante con capuchón | 10,2 kg | 773 m/s | 110 / 83 mm | 40 |
| 88 mm Pzgr. 40 | Núcleo de tungsteno | 7,3 kg | 930 m/s | 156 / 110 mm | 6 |
| 88 mm Sprgr. | Explosiva, 900 g | 9 kg | 820 m/s | – | 46 |

- Destruye a un Sherman de un tiro, de frente a 1.000 m y de costado a 2.000 m. A él, de frente, solo le entra la M72 a menos de unos 200 m;
  de costado y de atrás, el 75 mm de cerca. El Panzer II, nunca. Al Abrams no lo perfora de frente.
- Lo que no perfora casi no lo gasta (`wear`), como al Abrams.

### Sherman M4A1, producción temprana (enemigo)

30,3 t · 5,84 × 2,62 × 2,74 m · 350 CV netos · 34 km/h sostenidos · 5 tripulantes · torreta hidráulica, 24°/s.

| Zona | Espesor | Ángulo desde la vertical |
|---|---|---|
| Frente superior del casco | 51 mm | 37° a 55° |
| Frente inferior | 51 mm | 0° a 45° |
| Costado del casco | 38 mm | 0° |
| Parte trasera del casco | 38 mm | 0° a 10° |
| Techo del casco | 13–19 mm | 83° a 90° |
| Piso, adelante / atrás | 25 / 13 mm | 90° |
| Torreta: frente / costado / atrás | 76 / 51 / 51 mm | 30° / 5° / 0° |
| Mantelete / escudo del rotor | 76 / 51 mm | 0° |
| Techo de la torreta | 25 mm | 90° |

**Cañón M3 de 75 mm** (`ammo/m3_75mm.ron`), 90 proyectiles, de a uno: recarga de 4,5 s `ESTIMADA`.

| Munición | Tipo | Masa | V₀ | Perforación a 30°, 500 yardas | Dotación `ESTIMADA` |
|---|---|---|---|---|---|
| M61 | Perforante con capuchón | 6,79 kg | 619 m/s | 66 mm | 27 |
| M72 | Perforante maciza, pierde fuerza antes | 6,32 kg | 619 m/s | 76 mm | 18 |
| M48 | Explosiva, 666 g, con carga reforzada | 6,67 kg | 603 m/s | – | 45 |

- **Ametralladora: sí tenía.** Browning M1919A4 de 7,62 mm **coaxial**: 500 tiros/min, cajas de 250, 4.750 cartuchos. La de proa, la .50
  del techo y la munición fumígena M89 no están.
- **Mira:** telescopio de 3 aumentos y 12°19' de campo, con la retícula del manual TM 9-759. En Túnez muchos M4A1 tenían
  solo el periscopio, casi sin aumento: el telescopio es algo posterior, igual que el mantelete de nuestro modelo.
- El factor `i` de la M61 (0,60) sale de comparar la perforación publicada con la caída que marca esa retícula.
- Contra un Panzer II alcanza con 1 a 3 tiros desde cualquier lado, a 800 m. Contra otro Sherman, a 1.000 m entra por el
  costado y no por el frente inclinado; a 300 m, de frente, la M61 pasa 4 de cada 10 veces.

### Abrams M1A2

63,1 t · 7,92 × 3,66 m · turbina de 1.232 CV netos · 48 km/h a campo traviesa, 32 km/h en unos 8 s · 4 tripulantes · torreta 40°/s,
cañón 25°/s y de −10° a +20° · estabilizado en los dos ejes · **gira en el lugar** (`pivots`) · rueda motriz atrás.

**Cañón M256 de 120 mm** (`ammo/m256_120mm.ron`), de a uno: recarga de 5 s y reparto 22 + 20 `ESTIMADOS`. Coaxial M240 de 7,62 mm.

| Munición | Tipo (`Kind`) | V₀ | Perforación `ESTIMADA`, sobre su camino |
|---|---|---|---|
| M829A1 | Flecha (`Dart`): se gasta milímetro a milímetro, casi no rebota | 1.575 m/s | 560 mm a 2.000 m |
| M830A1 | Carga hueca (`ShapedCharge`): explota al tocar | 1.410 m/s | 350 mm, igual a cualquier distancia |

- **El blindaje real es secreto:** todo `armor/m1a2.ron` es `ESTIMADO`. El frente vale unos 600 mm contra flechas y 800 contra carga hueca
  (`shaped`), medidos con la inclinación que tienen las chapas en el modelo. El costado es fino: unos 46 mm.
- La munición va detrás de paneles (`vented`, `panels`): si le pegan, arde hacia arriba 9 s y se pierde, pero ni explota ni mata.
- Destruye a un Panzer II o a un Sherman de un tiro a 3.000 m. A él, un Sherman le entra de costado o por atrás; el Panzer II, por atrás, y de
  costado solo a quemarropa. Entre dos Abrams, de frente a 2.000 m la flecha no pasa; de costado, siempre.

### Consecuencia de diseño: el combate es asimétrico

Con estos datos, **la Pzgr. 39 no perfora el casco ni la torreta del Sherman por el frente, el costado o
atrás, a ninguna distancia**. La Pzgr. 40 perfora los 38 mm del costado o de atrás solo hasta **unos 260 m**
y con impacto casi perpendicular. El Sherman destruye al Panzer II de un tiro desde cualquier lado.

No se falsean los números: ese es el juego. Se gana con movimiento, terreno y puntería:

- Romper orugas y ruedas para inmovilizar.
- Cegar ópticas y periscopios con Sprgr. y MG 34.
- Dañar el cañón, trabar la torreta, pegarle a la rejilla del motor.
- Flanquear a menos de 250 m y usar la Pzgr. 40 contra motor, munición o tripulación.

**Un Sherman queda fuera de combate** cuando se agota su integridad (sección 7) o si se incendia la munición.
**Victoria:** los 4 fuera de combate. **Derrota:** que destruyan al jugador.

El combate es histórico por decisión de Emi: no se emparejan los números. La dificultad se ajusta en la **IA**
(detección, reacción, puntería), nunca en la física.

## 6. Balística

Cada proyectil es un cuerpo con masa integrado paso a paso. **Nada de impacto instantáneo**, tampoco para la MG.

```
a = g + a_arrastre(v − viento) + a_coriolis
a_arrastre = −½ · ρ · A · i · Cd(Mach) · |v_rel| · v_rel / m
a_coriolis = −2 · Ω × v
```

- `Cd(Mach)`: curva estándar G1 con factor de forma `i` propio de cada munición.
- `ρ` y la velocidad del sonido salen de temperatura, presión y altitud (`Environment`).
- Integrador RK4 en `f64`, con subpasos dentro de `FixedUpdate`.
- Colisión por barrido del segmento entre dos posiciones, para que un proyectil a 1.000 m/s no atraviese nada.
- Cada fuerza es un término independiente. La demo sale con viento cero y Coriolis apagado, pero los dos
  existen y tienen tests desde el principio.
- Dispersión propia del arma y velocidad heredada del tanque en movimiento.

### Valores de referencia para los tests

Obtenidos con una simulación previa (aire a 1,225 kg/m³, 340 m/s). `i` se ajustó para reproducir la caída de
perforación publicada entre 100 y 500 m con la ley de De Marre: **1,07 para la Pzgr. 39 y 1,10 para la Pzgr. 40**.

| Pzgr. 39 | 100 m | 300 m | 500 m | 800 m | 1.200 m |
|---|---|---|---|---|---|
| Tiempo de vuelo | 0,13 s | 0,44 s | 0,79 s | 1,47 s | 2,67 s |
| Velocidad | 720 m/s | 609 m/s | 509 m/s | 388 m/s | 300 m/s |
| Caída desde el eje del cañón | 0,09 m | 0,86 m | 2,70 m | 8,54 m | 26 m |
| Elevación necesaria | 0,05° | 0,16° | 0,31° | 0,61° | 1,24° |

| Pzgr. 40 | 100 m | 300 m | 500 m | 800 m |
|---|---|---|---|---|
| Tiempo de vuelo | 0,10 s | 0,34 s | 0,64 s | 1,29 s |
| Velocidad | 941 m/s | 747 m/s | 579 m/s | 384 m/s |
| Caída desde el eje del cañón | 0,05 m | 0,51 m | 1,69 m | 5,97 m |

- Validación independiente: con `i` = 1,07 la Sprgr. llega a 2.000 m en 6,1 s, dentro de los 5,5–6,5 s de su
  autodestrucción histórica.
- Viento cruzado de 5 m/s: 3,7 m de desvío a 1.000 m (Pzgr. 39). Se va a notar mucho.
- Coriolis a 35° N: 1,6 cm a 500 m y 11 cm a 1.200 m. Casi imperceptible con este cañón; va a importar con
  calibres y distancias mayores.
- Los tests de `crates/ballistics` reproducen todo esto con menos de 3 % de error. Para ver las tablas de tiro:
  `cargo run -p ballistics --example tabla`.

## 7. Blindaje y daño

Hecho en `crates/armor` (cálculo) y `crates/game/src/damage/` (marcas, barra, fuego). Datos en `assets/data/armor/*.ron`.

1. La placa sale de la pieza golpeada, su orientación y su posición (`Armor::plate`), con el espesor de los datos. El ángulo es el
   de la **malla visual**, promediado alrededor del impacto para que un bulón no cambie el resultado.
2. El impacto da placa, punto y ángulo real, incluyendo la inclinación del terreno y del tanque.
3. Perforación disponible: `P = P_ref · (v / v_ref)^1,43`, corregida por ángulo. Las tablas históricas son a
   30°: convertir antes de comparar con otros ángulos.
4. Resultado: rebote, impacto sin perforar, perforación parcial o perforación. Cerca del límite hay una
   variación aleatoria chica (±4 %), con semilla fija en los tests y capturas y distinta en cada partida.
5. Si perfora, el proyectil sigue con la energía restante y genera un cono de esquirlas. Se trazan rayos contra
   **módulos** (motor, munición, combustible, transmisión, cañón, anillo de torreta, ópticas, radio) y **tripulantes**.
6. Las orugas y las ruedas son piezas propias: absorben energía, se rompen y protegen lo que tienen detrás.
7. La explosiva de 2 cm daña por esquirlas y casi nada por presión.

### Integridad y barra de daño

Cada Sherman tiene una **integridad** de 0 a 100 % que resume el daño real a módulos, tripulación y exteriores. No
es un contador de impactos: un tiro que rebota casi no la mueve y uno que llega a la munición la agota. Como la
Pzgr. 39 no perfora el casco del Sherman, el daño acumulado a orugas, ruedas, ópticas, cañón y rejilla del motor
también suma, para que siempre haya progreso. El reparto de puntos es `ESTIMADO` y vive en los datos.

Cuántos tiros aguanta un Sherman de costado: unos 59 de Pzgr. 39 y 49 de Sprgr. a 200 m; de Pzgr. 40 a 120 m, entre 1 y 7.

**Finales** (`Fate`): explosión; **cook-off** (humo, chorros de fuego por las escotillas y a veces por el cañón, y la mitad de las
veces explota al final); incendio; o sin tripulación. Un incendio puede apagarse solo. Las probabilidades son `ESTIMADAS`. El
jugador se destruye igual que los demás.

**Averías** (`damage/faults.rs`, `vehicle/fitness.rs`; pedido de Emi). Lo roto deja de andar y lo dañado rinde menos (`Fitness`), en todos los tanques:

- Oruga cortada: solo gira alrededor de ella. Motor o transmisión rotos: no se mueve, pero frena. Torreta trabada: se apunta girando el tanque.
  Cañón roto: queda la ametralladora; dañado, desparrama más. Mira rota: no se puede entrar a ella.
- Heridos: el puesto queda vacío unos segundos y lo toma otro, que lo hace al 65 %. No se curan. En el Panzer II apunta el comandante.
- **La tripulación del jugador repara sola** (`Repairs`), de 10 a 28 s según qué sea; menos gente, más lento. Para la oruga hay que estar quieto. Queda a
  medias (`PATCHED`). Es una licencia de juego, para que una avería no arruine la partida: de verdad llevaba horas. Los tiempos son `ESTIMADOS`.
- Los enemigos no reparan: dejarlos quietos es una manera de ganarles.
- Se ven en una lista arriba del minimapa (`threat.rs`) y las canta el comandante.

**Daño por choque** (`damage/crash.rs`, `Condition::crash`; pedido de Emi), para todos los tanques, con todos los valores `ESTIMADOS`:

- La energía sale de las masas y de la velocidad con la que se cierran en el punto de contacto. Daña según la energía **por kilo propio**: el
  liviano la pasa mucho peor. Contra una roca, hasta unos 9 km/h no pasa nada, y a unos 27 se destroza lo que tocó.
- Se lastima lo que está cerca del golpe: orugas, mira, transmisión y, si es muy fuerte, la tripulación. **Si el cañón sobresale, pega primero y se
  daña él.** Una pared duele algo más de la mitad que una roca. Las caídas también cuentan (`FALL`); el borde invisible del mapa, no.
- No prende fuego: si agota el tanque, queda fuera de combate sin explotar.

**Marcas** (`marks.rs`): raspón si rebotó, abolladura si no pasó, agujero negro si perforó y hollín en estrella si explotó. Son
recortes de la malla golpeada, así que siguen la curva de la chapa. El negro es solo para lo que perforó.

- La barra aparece sobre el tanque **solo al recibir un impacto**, se ilumina, muestra el nivel (verde → rojo) y se
  desvanece a los pocos segundos. Nunca queda fija en pantalla.
- El daño también se ve en el tanque: marcas de impacto, orugas rotas, humo creciente.
- Al llegar a 0 % explota: detonación de munición, fuego, humo negro y restos. Queda la carcasa quemada.

Sobre la barra, una línea breve dice qué pasó («Rebotó», «No perforó: costado, 38 mm», «Oruga cortada: oruga derecha»).

**Recuadro de impactos** (`hitcam.rs`, `xray.wesl`; pedido de Emi, al estilo de War Thunder): arriba a la derecha, el tanque golpeado
en rayos X, visto desde el lado del que vino el tiro, con el recorrido del proyectil y de cada esquirla (`Report::core` y
`Report::splinters`) y las piezas alcanzadas: de amarillo a naranja si están dañadas, rojas si quedaron inutilizadas. **Sale solo
con los tiros que perforan el blindaje**: ni rebotes, ni abolladuras, ni orugas. Los tiros de una ráfaga se suman en el mismo
recuadro, que se va a los 5 s del último. Las formas de las piezas salen de sus cajas en los datos (`shape`). Es una escena aparte, con
su cámara y su capa, que solo trabaja mientras se ve; por eso la cámara del jugador se busca con `With<Orbit>` y no con `With<Camera3d>`.

**Recuadro de averías** (`chart.rs`, pedido de Emi, como en iRacing): arriba a la izquierda, el tanque del jugador **visto desde arriba**, con el frente
hacia arriba. Sale cada vez que algo queda peor, por un tiro o por un choque, y se va a los 5 s. Los colores son los de los rayos X; lo recién dañado
titila, y un anillo marca dónde fue el golpe. La torreta se dibuja siempre hacia adelante, y las miras, más grandes de lo que son.

## 8. Cámara, mira y controles

**Tercera persona:** cámara orbital con brazo elástico que evita atravesar terreno y tanques. Mouse o stick
derecho la giran libremente; si el tanque avanza y no se toca la cámara, vuelve de a poco detrás. La torreta
sigue el punto apuntado a su velocidad real. Hay dos marcas: un punto blanco, a dónde se quiere apuntar, y un círculo
amarillo, dónde pegaría el tiro ahora (se calcula la trayectoria entera, con la velocidad del tanque). En esta vista el
artillero corrige solo la caída, con la tabla de tiro. El punto blanco está más arriba que el centro de la pantalla: así el
tanque no lo tapa y con la cámara en su lugar se apunta a lo lejos.

**Mira TZF 4** (`sight.rs`): se entra y se sale con un toque, no hace falta mantener nada apretado (pedido de Emi). Vista
circular con 2,5 aumentos y 25° de campo, fija al cañón: se mueve a la velocidad de la manivela. Se apunta con la **punta del
triángulo grande**. El jugador **pone la distancia** (0 a 1.200 m, de a 50): el disco gira hasta que el número queda bajo el
puntero, el triángulo baja y el cañón sube lo que dice la tabla de tiro. Al entrar, la distancia ya viene estimada; corregirla y
calcular la anticipación quedan a su cargo. La mira está unos 30 cm a la derecha del cañón y paralela a él: ese corrimiento se simula.

**La retícula es una reconstrucción.** No apareció un dibujo de la TZF 4: el mecanismo y la disposición son los de la TZF 5b, del
mismo fabricante. La escala hasta 1.200 m para las dos armas sí es de la TZF 4. La separación de los triángulos (8 milésimas) es
`ESTIMADA`. La dibuja `tools/textures/build_sight.py`. Si aparece un dibujo original, reemplaza a esta.

2,5 aumentos es lo histórico, pero es poco zoom: a 800 m un Sherman es más chico que el triángulo. Si a Emi no le alcanza, se
agrega un nivel extra opcional que no sea el predeterminado.

**Mira del Sherman** (`Reticle::Lines`): no se pone distancia. Tiene una cruz y una raya cada 400 yardas (8, 16, 24… son cientos de
yardas); se levanta el cañón hasta que la raya de la distancia queda sobre el blanco. Al entrar, el cañón ya viene levantado para lo que
se apuntaba. Las rayas son para la M61. Una prueba las compara con la tabla de tiro.

**Mira del Tiger, TZF 9c** (`Reticle::Dial` con `wide`): igual que la del Panzer II, con el disco hasta 4.000 m, de a 100, y dos aumentos: 2,5 y 5.
Se entra con el menor y se cambia con C, R3 o la cruceta ↑ ↓. La ametralladora llega a 1.200 m
(`coaxial_range`). El campo de 25° y 14° es el de la TZF 9d, de la misma familia. La retícula es una reconstrucción.

**Mira del Abrams** (`Reticle::Laser`): se lleva el punto al blanco y se tira. El láser mide una vez por segundo, y el cañón se corre solo por
la caída, por el movimiento del blanco y el propio, y porque la mira va en otro lado. El cuadradito avisa que el cañón ya está en su lugar.
Tiene 10 y 3 aumentos, que se cambian con la rueda, con Z y X, con C y R3 o con la cruceta ↑ ↓. La retícula es una reconstrucción `ESTIMADA`.

**Binoculares** (`binoculars.rs`, pedido de Emi): B, o mantener LB. Son del comandante: se mira para cualquier lado y el cañón sigue apuntando a
donde estaba. Mientras tanto no se tira. Al ponérselos **miran para donde el comandante acaba de cantar** (`Commander::pointing`, hasta 12 s
después y una sola vez); si no, para donde se apuntaba. Al bajarlos, la cámara queda en lo que se miraba; si se pide la mira, la torreta gira
hacia ahí. El aumento es variable, de 4 a 12 (a 20 en el Abrams), y se recuerda; C o R3 recorren cuatro niveles (`next_level`): es una licencia pedida por Emi, los reales eran fijos,
de 6 aumentos y unos 8,5° de campo. La escala está en milésimas: un Sherman de frente que ocupa 3 está a unos 900 m. El Abrams tiene láser.
Lo que dependa de estar mirando por un ocular usa `Eyepiece::up`.

**Torreta fija al doblar:** aunque el casco gire, sigue apuntando al mismo lugar. Es una ayuda de juego pedida por Emi, no
histórica (`holds_aim` en la ficha). Para llegar a un blanco nuevo sí gira a su velocidad real.

**Límites y stick:** la mira no pasa de la elevación real del cañón respecto del casco (`elevation` en la ficha de cada tanque).
El stick derecho ignora el desvío vertical al barrer de costado, y sube y baja más lento: pedido de Emi, `look_stick`.

**Cambiar de munición es cambiar el cargador:** tarda, y el cargador empezado se conserva. Abajo, en el centro, hay cuatro
recuadros con imagen: las tres municiones y la MG 34. El que se recarga queda gris y se aclara de izquierda a derecha.
Recorrerlos con Y no toca el cargador hasta que el jugador se queda en uno 0,8 s (`SETTLE`, pedido de Emi); pasar a la MG 34 deja el cañón cargado.

| Acción | Teclado y mouse | Xbox One |
|---|---|---|
| Avanzar, retroceder, girar | W A S D | Stick izquierdo |
| Girar cámara / apuntar | Mouse, o flechas | Stick derecho |
| Disparar lo elegido | Clic izquierdo o Espacio | RT |
| Disparar la ametralladora sin elegirla | F | RB |
| Entrar a la mira y salir | Clic derecho o Q | LT (L2) |
| Elegir | 1 y 2 perforantes · 3 explosiva · 4 ametralladora (en el Abrams, 3 o 4) | Y (siguiente) |
| Binoculares | B (poner y sacar) | Mantener LB |
| Recargar | R | X |
| Distancia de la mira (Panzer II, Tiger) | Rueda, o Z / X | Cruceta ← → |
| Aumento de la mira (Tiger, Abrams) y de los binoculares | C; rueda, o Z / X, donde no hay distancia que poner | Cruceta ↑ ↓, o R3 |
| Frenar | Tecla contraria a la marcha (S si avanza); si se mantiene, retrocede | Stick izquierdo, igual |
| Cámara a su posición original | C | R3 |
| Enderezar el tanque | Retroceso | Vista |
| Empezar de nuevo | F5; tras ganar, Enter | Mantener Menú 1 s; tras ganar, un toque |
| Ayuda / formas de choque / nivel gráfico | H / F3 / G | – |
| Llamar al comandante | T | A |
| Prender y apagar el minimapa / el radar | M / N | Mantener cruceta ↑ / ↓ (por la mira y los binoculares cambian el aumento) |
| Pausa | Esc | Tocar Menú |

La cámara en tercera persona **no tiene zoom**: el zoom es entrar a la mira, donde se ven solo los aparatos de puntería.
Se puede jugar entero sin mouse. Al cambiar un control hay que corregir también la ayuda: `menu/help.rs`, y `HELP` en `hud.rs`.
No usar Ctrl + flechas ni Cmd: macOS los reserva para el sistema.

## 9. Mundo, enemigos y presentación

- **Terreno:** 2 × 2 km con mapa de alturas, llanura, dunas bajas, wadis y un djebel rocoso. Las ondulaciones son
  parte del juego: tienen que permitir acercarse a menos de 250 m sin ser visto. Arena, grava y roca se mezclan
  según pendiente; matorral, piedras y chumberas instanciados.
- **Movimiento** (`vehicle/`, a 120 pasos por segundo): sale de fuerzas. Resorte y amortiguador por rueda; el agarre depende
  de cuánto se deforma la arena (Janosi-Hanamoto); potencia real del motor. El stick pide **velocidad y giro**, y el
  conductor los sigue de a poco. Se dobla frenando la oruga de adentro, y parado gira sobre ella; no hay giro con las
  orugas opuestas. La pendiente máxima (unos 30°) y la inclinación son consecuencia de las fuerzas.
- **Fluidez ante todo** (pedido de Emi al probarlo): poco cabeceo y nada de tirones. Los cambios de marcha no cortan el empuje;
  marcha y vueltas solo alimentan los indicadores y el sonido. Los tests `stick_ride_*` manejan con un pulgar tembloroso
  simulado y fallan si hay tirones o cabeceo de más: correrlos ante cualquier cambio de manejo.
- **Choques:** casco, orugas, torreta y cañón son sólidos, igual que las rocas, los tanques y la carcasa. Las piedras
  chicas no frenan y los arbustos se aplastan. Los golpes fuertes lastiman (sección 7).
- **Disparo** (`weapons/`): `gun.rs` lleva cargadores y cadencia, `projectile.rs` el vuelo, los choques y los rebotes, y
  `effects.rs` lo que se ve. Cada impacto sale como mensaje `Impact`, con la pieza golpeada y el resultado.
  Los tiros muy rasantes rebotan en arena y roca (ángulos `ESTIMADOS`); en los tanques lo decide el blindaje.
- **Huellas** (`trails.rs`, `trail.wesl`): cintas detrás de la última rueda de cada oruga, con el largo de eslabón y el dibujo de
  cada tanque (`width`, `link_pitch`, `chevron` en la ficha). Multiplican la luz del suelo en vez de taparlo. Se borran a los
  5 minutos (`ESTIMADO`) y al reiniciar. Lo que va pegado al suelo usa `Terrain::surface`, no `height`.
- **Polvo y escape** (`dust.rs`): el polvo sale según la velocidad de cada oruga y lo que raspa al doblar; de lejos delata a los Sherman
  que patrullan. El escape sale por los caños de cada modelo (`exhaust` en la ficha), más oscuro al acelerar de golpe.
- **Humo, fuego y polvo** (`particles.rs`, `puff.wesl`): bocanadas con relieve que reciben el sol, se tapan la luz entre ellas (grilla en
  `shade`), se alumbran con el fuego cercano y se funden con lo que tocan. `heat` es la temperatura: la llama se enfría y termina en humo.
  Se dibujan después de todo lo demás que es transparente (marcas, huellas).
  La brisa (`BREEZE`, `ESTIMADA`) mueve solo lo que se ve: el viento de los proyectiles sigue en cero.
- **Chumberas** (`scatter.rs`): en manchones, como las que rodeaban las chacras de Sidi Bou Zid. Tapan la vista, pero no frenan
  tanques ni proyectiles, y se aplastan.
- **Detalle según la distancia** (`tank.rs`): cada pieza pasa a una versión liviana a los 60 m y a otra a los 180 m. Los tiros se
  calculan siempre contra el modelo completo, las sombras se eligen por la cámara del juego (`ShadowLodOrigin`), y una pieza con marcas
  conserva todo su detalle. Con 31 tanques en pantalla se pasa de 59 a 67 fps; con los 7 actuales no cambia.
- **Sherman fijos (2):** quietos, con el motor en marcha.
- **Sherman lejano (1, además de los 4):** en la cima del djebel, al noreste, a 850 m del arranque, para probar el tiro lejano
  (pedido de Emi). La cima está aplanada a propósito (`summits` en `demo.ron`).
- **Cielo** (`map::sky` y `sky/` en el juego, pedido de Emi): cada mapa tiene hora, nubes (0 a 100) y luna. Lugar y fecha reales: Sidi Bou
  Zid, 14 de febrero de 1943, con la hora de Túnez de ese día (en campo verde, Normandía). El sol y las estrellas están donde estaban; la fase de la luna la elige
  quien hace el mapa, o sale al azar en cada partida, y aparece en el lugar del cielo que le toca a esa fase. La hora no avanza durante la
  partida.
- **La exposición de la cámara es fija:** de noche no se abre, sino que se aumenta la luz del cielo (`SUN_GAIN`, `GREY`, `MOONLIGHT`,
  `STARLIGHT`, `ESTIMADOS`). Así el fuego y los fogonazos conservan su brillo. Todo lo que se ilumine por su cuenta (como el humo) tiene
  que usar `Daylight`.
- **Nubes** (`sky.wesl`): con volumen, a pantalla completa, y corren con el viento. El mismo dibujo oscurece lo que queda a su sombra,
  porque en la Mac Bevy no puede proyectar texturas desde el sol. `cloud_steps` es la calidad. La luna se dibuja al doble de su tamaño
  real y la Vía Láctea está ubicada bien, pero sus manchas son inventadas.
- **Montañas de alrededor:** son sólidas hasta 2.400 m (`horizon_collider`), así los tiros largos pegan. No se llega manejando.
- **Sherman móviles (2)** (`ai/drive.rs`): recorren puntos elegidos al azar dentro de una zona (`motion: Patrol(radio)` en el mapa), esquivando pendientes, rocas
  y tanques, con pausas y cambios de velocidad. Manejan con los mismos pedidos que el jugador. Los detiene una oruga cortada, el
  motor o la transmisión rotos o el conductor herido.
- **Enemigos que disparan** (`ai/`, pedido de Emi; IA propia, sin bibliotecas): `watch.rs` mira, `gunner.rs` apunta y tira, `drive.rs` maneja.
  Usan los mismos pedidos que el jugador (`Driver`, `Trigger`, `Turret`), con la misma balística: **sin trampas**. Lo que saben sale de
  `Lookout::contact`, nunca de la posición real. Ven con rayos contra el terreno, las rocas y los tanques; las chumberas tapan. Influyen la
  distancia, el tamaño, el movimiento, el fogonazo, la noche y para dónde miran. Con 0 tiros de cañón no disparan: sirven de blanco.
- **Niveles de tripulación** (`map::Skill`, `crews.ron`, todo `ESTIMADO`): novata, entrenada, regular (la normal), veterana y élite. Cambian
  a qué distancia descubren, cuánto tardan, cuánto yerran y corrigen, y qué saben hacer (avisar por radio, dar el frente, correrse, buscar).
  `NoThreat` (inofensiva, pedido de Emi) no tira ni reacciona, para probar cosas: `Skill::crew()` da `None` y no lleva `Lookout`.
  Las pruebas `better_crews_*` comparan los otros cinco: a 600 m, contra un blanco quieto, aciertan entre un 15 y un 87 %, aproximadamente.
- **Lo que ve el jugador** (`threat.rs`): su barra abajo a la izquierda, qué pasó con el último impacto, y una marca alrededor del centro
  hacia el lado del que vino, roja si perforó.
- **Victoria y reinicio** (`mission.rs`): cuentan los cuatro con `Objective`; el del djebel es un extra. Al caer el último, a los
  4 s sale el cartel con tiempo, tiros y aciertos; el de derrota, igual. `Restart` repone tanques, munición y cámara sin volver a cargar nada.
- **Proyectil:** trazadora luminosa, estela tenue, impacto distinto en arena, roca y acero, rebotes visibles.
- **Sonido** (`audio/`, prioridad alta): cada tanque es una fuente espacial con motor según régimen y chirrido de orugas según
  velocidad; Panzer y Sherman suenan distinto. Disparos propios para cada munición de 2 cm y para la MG 34, vainas,
  cambio de cargador, impactos según material y explosión. **Retardo por distancia** a la velocidad del sonido.
  Para que algo suene se escribe un mensaje `Sound`. Volúmenes y alcances están en `RECORDINGS` y son `ESTIMADOS`. Los motores
  salen de grabaciones de un T-26 y de un M4 reales.
  **Todo pasa por la mezcladora propia** (`audio/mixer.rs`): los reproductores de Bevy meten unos 85 chasquidos por segundo si la
  grabación no está a la frecuencia de la placa o cambia de tono. No usar `AudioPlayer` ni `PlaybackSettings` para los sonidos.
  También hace el espacio 3D, porque Bevy solo reparte entre izquierda y derecha (`hear`): de un lado llega antes y más nítido a
  un oído; de lejos llega más bajo, sin agudos y con más eco. Los golpes contra la chapa son secos y graves: nada de campanadas
  (pedido de Emi). Emi aprobó el sonido del motor: no tocarlo sin que lo pida.

### Minimapa y radar (`instruments/`, pedido de Emi)

- Los dos abarcan **800 m** (`RANGE`), y **200 m entre las casas** (`TOWN_RANGE`; cambia solo, porque a 800 una casa mide un punto). El radar viene prendido y el minimapa, **apagado** (pedido de Emi); se cambian por separado y se recuerda. En las capturas, `--keys 300:KeyM` lo prende. Por la mira y en la pausa no se ven.
- **Minimapa** (`minimap.rs`): abajo a la izquierda, norte arriba, el tanque propio en el centro. Muestra a todos los enemigos, aunque no se los
  vea, salvo a los que están en un pueblo: esos aparecen 8 s cuando se los ve o los marca el radar (`search`), así hay que buscarlos. El dibujo del relieve es el del editor (`map::chart`): cambiarlo ahí cambia los dos.
- **Radar** (`radar.rs`, la antena; `scope.rs` y `radar.wesl`, la pantalla): abajo a la derecha, mira hacia adelante **del casco**, 90° para cada
  lado, y va y vuelve en 4 s. La línea de rayas es la torreta. Es una ayuda de juego: ningún tanque de 1943 llevaba radar.
- Los pulsos rebotan de verdad: el suelo devuelve más donde da de frente a la antena, y lo que está detrás de una loma o de una roca no aparece.
  Atraviesa las plantas.
- **Todo verde** (pedido de Emi): un contacto es un tanque, sin distinguir amigos, enemigos ni carcasas. Para eso está el minimapa.
- La pantalla es de fósforo: lo dibujado queda fijo en el vidrio y se apaga en 3 s (`PERSISTENCE`). Al doblar, cada contacto deja atrás su
  eco anterior, más débil; es así a propósito, no hay que corregirlo.
- **El minimapa se guarda hecho** (`map::minimap`, pedido de Emi): una imagen al lado del mapa, que escribe el editor al guardar, con la marca
  de la receta del terreno. Si no coincide, el juego la calcula y no la guarda. **Al cambiar cómo se dibuja o cómo sale el terreno, subir
  `EDITION`** y volver a guardar los mapas del repo.
- Las casas y tapias devuelven el pulso y tapan lo de atrás: se calculan por su planta (`Layout::solids`). Lo sólido que no sea del pueblo
  tiene que llevar `Reflector` para devolver eco.

### El comandante (`commander/`, pedido de Emi)

- Canta cada tanque enemigo **una sola vez**, la primera que lo ve («Sherman! Elf Uhr! Neunhundert Meter!»), y contesta cuando se lo llama. A los que
  están juntos los canta juntos. Además avisa si les tiran desde donde no veía a nadie, si se incendian, qué se rompe y cuándo vuelve a andar.
- Ve como una tripulación veterana, con las reglas de `ai/watch.rs`: **nada que esté fuera de su vista**. Si lo hieren, se calla.
- Al llamarlo: si se le apunta a un tanque, contesta por ese; si no, hasta tres grupos, del más peligroso (el que apunta o tiró, el que puede
  perforar, el más cercano) al menos.
- Horas del reloj, con las 12 adelante **del casco**, como el radar. Distancia a ojo, con error (`ESTIMADO`); en el Abrams, la del láser.
- Habla en el idioma de la tripulación (`Tongue`) y abajo sale lo que gritó con la traducción. El Sherman, en yardas, como su mira.
- **Dos voces por idioma**, elegidas por Emi: se sortea una en cada partida y no cambia hasta la siguiente.
- Las voces las inventa Qwen3-TTS (`tools/audio/build_commander.py`), en partes que el juego une. Los números y textos de cada parte están en
  `audio/commander_*.ron`: no se editan a mano. Un tanque o una distancia nueva se agrega en el script y en `speech.rs`; la prueba
  `everything_it_can_say_is_recorded` avisa si falta algo. Falta el ruso, para el T-80.

### Pueblo (`map::town` y `town/` en el juego, pedido de Emi)

- **Receta** (`Town`, dentro de `Land`): lugar, número, giro, calles en cada sentido (13 × 16, normalmente: unos 800 × 870 m y 2.400 casas; de 2 a
  18) y cuánto se tuercen. Con los mismos números salen las mismas casas. El terreno se empareja debajo. `cargo run --release -p map --example plano` dibuja el plano.
- `plan.rs` traza calles, plaza, casas, tapias y cosas de la calle; `field.rs` mide distancias en una grilla: qué hay en cada punto (`look`),
  cuánto lugar (`room`) y por dónde ir (`route`). Negocios, iglesia y municipalidad en el centro; casas, galpones y graneros afuera. Las dos
  calles principales están asfaltadas y las demás son de barro.
- **Carreteras** (`roads.rs`, pedido de Emi: tienen que venir como de otro pueblo): dos cruzan el pueblo, y tres si tiene 9 calles o más. Siguen con
  curvas amplias hasta 3 km, más allá del borde del mapa, buscando dónde se sube menos; el terreno se empareja debajo y no crece nada
  encima. Fuera de la zona del pueblo están en `shape.roads()`, no en la grilla, y se dibujan con su propia imagen (`roads_image`).
- **Manzanas verdes** (`Green`, pedido de Emi): una cada 32, vacías, con pasto y barro mezclados en distinta proporción.
- **Rendimiento con el pueblo grande**, medido en la Mac en `alto`: desde 120 m (`PLAIN`) cada casa se dibuja con una versión simplificada
  (`Shape::coarse`), con seis veces menos triángulos. Con todo el pueblo a la vista eso sube de 46 a 57 fps; en la calle no baja respecto del pueblo chico.
- **Casas** (`house.rs`): armadas por código, con un solo material de texturas apiladas (`building.wesl`). De noche se prenden faroles y ventanas.
  Son sólidas las casas, las tapias y la fuente (`Masonry`); árboles, faroles, mesas y barriles se voltean o se aplastan. Los tiros dejan marca
  en la pared (`Surface::Masonry`). Todavía no se rompen.
- **Los enemigos** andan con `Layout::route` por las calles y, si se traban o van y vienen en el mismo lugar, prueban maniobras, cada vez una
  distinta (`escape`). La prueba
  `patrols_find_their_way_around_town` maneja 20 tanques en 4 pueblos y falla si alguno queda 16 s quieto.
- **Paisaje** (`Climate`): desierto o campo verde, con lotes, setos y árboles (`parcel.rs`). El campo lleva el cielo de Normandía del 10 de junio
  de 1944; hay que llamar a `Map::settle` al cambiarlo.
- **`maps/saint-aurele.ron`**: pueblo inventado, con cinco Sherman escondidos en patios y tres que patrullan. Un Panzer II en Normandía contra
  Sherman es raro para 1944: se eligió por ser el tanque de Emi, y se cambia en el editor.
- En el editor: panel «Pueblo»; en el mapa, la casita lo mueve y el punto lo gira.

### Presentación, pausa y ayuda (`menu/`, pedido de Emi)

- **Presentación:** aparece enseguida y el mapa se carga atrás; «Nuevo juego» espera si todavía falta. Opciones: nuevo juego,
  cargar mapa, configuración, ayuda y salir, que pregunta antes y viene con el «No» elegido. Todo anda con teclado, mouse y control.
- **Mapa predeterminado** (`Map::usual`, pedido de Emi): `maps/sidi-bou-zid.ron`, que Emi cambia con el editor; se lee al abrir el juego o el editor.
  `demo.ron` queda fijo: es el de las pruebas y el que se usa si falta aquel. Para capturas que haya que comparar, `--map demo`.
- **Cargar mapa** (`menu/maps.rs`): el de la demo y los de `maps/`, que se leen al abrir la lista. Elegir uno empieza a jugarlo; queda puesto
  para «Nuevo juego» hasta cerrar el juego. Un archivo que no se entiende aparece apagado, con el motivo.
- **Cambio de mapa con el juego abierto** (`ChangeMap`, en `world.rs`): lo que depende del mapa se arma en `LayOut` y se marca `Scenery`, que se
  saca al poner otro. Todo lo nuevo que dependa del terreno va ahí, no en `Startup`. En pausa los mensajes viejos no se borran: no usar si
  están vacíos para saber si algo terminó.
- **Pausa** (Esc o tocar Menú): seguir, empezar de nuevo, configuración, ayuda y volver a la presentación. Con un menú abierto no corre el tiempo
  del juego (`Time<Virtual>`), no se oye la partida y los controles no llegan al tanque (`menu::playing`).
- **Configuración**, también desde la pausa: cuándo habla el comandante, y el idioma (`crates/common`): inglés, que es el inicial, o español. Se recuerda como el nivel gráfico.
  Los nombres de chapas y piezas están en español en los datos y se traducen en `PARTS`; un test avisa si falta alguno. El idioma
  es uno solo para el juego y el editor (menú «Language»): al cambiarlo en uno, el otro abre igual.
- **Ayuda:** solo el contorno del control, el teclado y el mouse, en gris y sin relleno (pedido de Emi); lo que se usa lleva el color de
  su tema, y se rellena al apretarlo. En la partida, el cartel de controles está oculto hasta tocar H.
- **Imágenes** (`textures/menu/`): el fondo es una foto sacada con el propio juego (`title_map.ron`). El nombre y las opciones están
  dibujados con tipografías OFL, que no se incluyen; por eso una opción nueva se agrega en `LABELS` de `build_title.py` y de `view.rs`.
- Todas las medidas son relativas al alto de la pantalla (`view::u`, sobre un diseño de 900). Tiene su propia cámara, por encima de todo.

### Mapas y editor (pedido de Emi, inspirado en el Mission Editor de DCS)

- **Archivo de mapa** (`map::Map`, RON): recetas del terreno (`Land`: número, cerros, cordilleras y cantidades), el cielo (`Sky`), el jugador y los
  enemigos, cada uno con posición, rumbo, torreta, fijo o móvil, tripulación, daño inicial, munición y si cuenta para ganar. El relieve no se
  guarda: se calcula de nuevo, igual en el juego y en el editor. **Cambiar `land.rs`, `sowing.rs` o `noise.rs` cambia todos los mapas.**
- En los archivos y en el editor los rumbos son de brújula, en grados: 0 es el norte y 90 el este.
- Cuadros de 100 m: letras A–T de oeste a este y números 1–20 de norte a sur. Las coordenadas E y N se cuentan en metros desde la
  esquina suroeste (`view.rs`).
- El jugador y los enemigos pueden ser cualquier `Model`: se elige en el panel, en la ficha de cada tanque o con clic derecho. Los modelos y cuánta munición llevan están en `units.ron`;
  el reparto de la del Sherman es `ESTIMADO`. Con 100 % de daño un enemigo aparece como carcasa. Sin tiros de cañón, no explota.
- **Mapa nuevo** (`start.rs`, pedido de Emi): una ventanita con una foto de cada lugar (`Setting`: desierto, pueblo de la Segunda Guerra, campo
  verde). Es solo el punto de partida: un mapa no guarda de qué tipo es, sino su `climate` y su `town`, que se cambian en el panel. Un lugar
  nuevo se agrega ahí, con su foto en `textures/editor/` (capturas del juego, 640 × 320).
- `editor.rs` lleva el estado y la historia para deshacer; `canvas.rs`, el mapa y el mouse; `relief.rs`, el fondo; `panels.rs`, el resto.
  Las pruebas manejan el editor entero con un mouse simulado. No llamar a `ctx` dentro de `input(|…|)`: egui se traba.
- **Tres dedos en el pad** (`trackpad.rs`, pedido de Emi; solo en la Mac): hacia arriba acerca y hacia abajo aleja, con cualquier herramienta y
  también sobre un tanque. Emi tiene activado «arrastrar con tres dedos», que manda a la vez un arrastre de mouse: se ignora,
  y la flecha se deja quieta.

### Agregar un tanque

`map::Model` es la clave: al sumar uno, el compilador señala cada `match` por completar (ficha, blindaje, armas, modelo 3D y sonidos del motor).
Además hacen falta sus datos en `tanks/`, `armor/`, `ammo/` y `units.ron`, sus imágenes de munición (`PICTURES` en `hud.rs`) y
sus sonidos de disparo (`REPORTS` en `audio/mod.rs`) y su nombre en las voces del comandante; las pruebas avisan si falta alguno. Las municiones se identifican por el nombre. El que no tiene
carcasa propia, como el Panzer II o el Tiger, usa su mismo modelo quemado y con la torreta corrida. Los fogonazos, explosiones y marcas crecen
con el calibre y el explosivo.

### Assets

Los tanques salen de modelos CC-BY de Sketchfab, separados en piezas y repintados para Túnez 1943. Rocas, arbustos y
suelos son CC0 de Poly Haven; las chumberas las generan nuestros scripts. Los sonidos, CC0 o CC-BY. No usar modelos extraídos de otros juegos, aunque digan CC-BY.
Marcas: cruz alemana y palmera del DAK **sin la esvástica**; estrella estadounidense en los Sherman.

- **Tiger:** el original ya es el tardío. Va pintado de arena como el Panzer II, con cruz y palmera. Sin carcasa propia.
- **Abrams:** M1A2, con su pintura arena original. No tiene carcasa propia. `build_tanks.py` acepta también descargas en glTF.
- **Panzer II:** Ausf. C, con escotilla partida, sin cúpula y con las chapas frontales agregadas.
- **Sherman:** es un M4A1E9, de casco fundido como el M4A1. Se le plegaron los faldones de posguerra. Hay una carcasa
  quemada aparte para cuando explota.
- **Piezas de cada `.glb`:** `Hull`, `Turret`, `Gun` (hija de `Turret`), `Sprocket_L/R`, `Idler_L/R`, `Wheel_L0…/R0…`,
  `Track_L/R` (vacío, con los eslabones `Link_L_000…` como hijos), cada una con su eje de giro. Frente hacia −Z, origen en el suelo.
- **Texturas:** KTX2 con mipmaps, fuera del `.glb`, porque Bevy no lee `KHR_texture_basisu`. `tank.rs` las asigna por
  nombre de material: `_color`, `_normal` y `_orm` (oclusión, rugosidad, metal).

Para regenerar todo a partir de las descargas originales (no están en el repo; ver `assets/CREDITS.md`):

```
blender -b --factory-startup --python tools/blender/build_tanks.py -- MODELO DESCARGA HORNEADO
blender -b --factory-startup --python tools/blender/build_lods.py      # después de cambiar un tanque
python tools/textures/paint_tanks.py MODELO TEXTURAS_ORIGINALES HORNEADO TRABAJO
blender -b --factory-startup --python tools/blender/build_scatter.py -- DESCARGAS_POLY_HAVEN
python tools/textures/build_terrain.py DESCARGAS_POLY_HAVEN TRABAJO
blender -b --factory-startup --python tools/blender/build_cactus.py
python tools/textures/build_cactus.py TRABAJO
blender -b --factory-startup --python tools/blender/render_foliage.py      # argumentos de cada paso: en los scripts
blender -b --factory-startup --python tools/blender/build_trees.py
python -I tools/textures/build_town.py TEXTURAS_POLY_HAVEN RAMAS TRABAJO TIPOGRAFÍA
blender -b --factory-startup --python tools/blender/build_ammo_icons.py      # con -- NOMBRES dibuja solo esos
python tools/textures/build_hud_icons.py
python tools/textures/build_sight.py
python tools/textures/build_binoculars.py
python -I tools/textures/build_sky.py CATÁLOGO_DE_YALE MAPA_DE_LA_LUNA
python tools/textures/build_title.py FOTO TIPOGRAFÍAS      # cómo sacar la foto y qué tipografías: en el script; con - en vez de FOTO, solo las letras
python tools/textures/build_controls.py DIAGRAMA_DE_XELU
python tools/audio/build_audio.py DESCARGAS_DE_SONIDO [PASOS]
python tools/audio/build_wind.py
python tools/audio/build_commander.py TRABAJO [VOZ...]      # solo en una Mac con Apple Silicon; qué instalar, en el script
```

## 10. Plan de trabajo

Cada fase termina en algo que se puede ejecutar y probar. Primero jugable con cajas grises, después lindo.

- [x] **Fase 0. Base y riesgos.** Workspace, CI en macOS y Windows, Git LFS, Blender. Escena mínima con cielo y
      sombras. **Probar el control de Xbox One en la Mac y en Windows.**
      *Listo cuando:* la misma escena abre en las dos máquinas y se leen los sticks y gatillos.
- [x] **Fase 1. Balística.** Crate `ballistics`, datos de munición y tablas de tiro.
      *Listo cuando:* los tests reproducen la sección 6 con error menor al 3 %.
- [x] **Fase 2. Manejo y cámara.** Suspensión, orugas animadas, torreta, cámara, controles y choques. *Hecha antes que la 1.*
      *Listo cuando:* se maneja bien por terreno irregular con teclado y con control. Probada por Emi con el control; quedan ajustes finos.
- [x] **Fase 3. Disparo.** Cañón, MG 34, cargadores, trazadoras e impactos.
      *Listo cuando:* se ve la parábola del proyectil y pega donde predice la tabla de tiro.
- [x] **Fase 4. Blindaje y daño.** Crate `armor`, placas, módulos, tripulación, marcas y HUD. Aprobada por Emi.
      *Listo cuando:* los tests cubren cada zona del Sherman con cada munición.
- [x] **Fase 5. Mira TZF 4.** Vista óptica, retícula, distancia, paralaje. Aprobada por Emi.
      *Listo cuando:* con la distancia correcta se le pega a un Sherman quieto a 800 m.
- [x] **Fase 6. Sherman y barra de daño.** 2 quietos y 2 en recorrido aleatorio, integridad, barra, explosión, sonidos
      básicos, victoria y reinicio.
      *Listo cuando:* se pueden destruir los 4 de principio a fin. **Primera versión jugable.**
      Aprobada por Emi.
- [x] **Fase 7. Modelos y terreno.** Panzer II, Sherman y desierto definitivos, huellas, chumberas y versiones livianas de los
      tanques lejanos. Falta que Emi la pruebe.
- [x] **Fase 8. Efectos, sonido y rendimiento.** Polvo, escapes, humo, fuego y niveles gráficos. Aprobada por Emi. DLSS y la
      medición en la 3090 quedan para cuando se retome Windows.
      *Listo cuando:* cumple los objetivos de rendimiento en las dos máquinas.
- [x] **Fase 9. Editor de mapas.** Terreno al azar, ubicar tanques y darles parámetros, medir, guardar y abrir, y jugar el mapa.
      *Listo cuando:* un mapa hecho en el editor se juega con `--map`. Falta que Emi la pruebe.
- [x] **Fase 10. Presentación.** Pantalla inicial, pausa, ayuda con el control y el teclado dibujados, y confirmación al salir.
      Falta que Emi la pruebe.
- [x] **Fase 11. El pueblo.** Casas, calles, luces de noche, campo verde, enemigos que andan por las calles, radar que rebota en las paredes
      y minimapa guardado. *Listo cuando:* se juega `--map saint-aurele` de principio a fin. Aprobada por Emi, que pidió después
      agrandarlo al triple, con carreteras y manzanas verdes: hecho y aprobado.

### Para después (lista de Emi, 29/12/2026)

Anotado, sin orden ni fecha. No empezar ninguno hasta que Emi lo pida.

- [x] ~~Minimapa y radar.~~
- [x] ~~Escenario urbano de la Segunda Guerra.~~
- [x] ~~En el editor, elegir con una foto dónde es un mapa nuevo: desierto, pueblo o campo verde.~~
- [x] ~~Otro tanque alemán de la Segunda Guerra: el Tiger.~~
- [x] ~~Un comandante que cante los tanques enemigos en su idioma, con la traducción en pantalla.~~
- [ ] Destrucción de las casas: que se agujereen y se derrumben con los tiros o al atropellarlas.
- [ ] Escenario urbano: pueblo en las afueras de Kandahar.
- [ ] Tanque ruso moderno (T-80).
- [ ] Artillería móvil.
- [ ] Ampliar el terreno a un cuadrado más grande.
- [ ] Agua en el terreno: ríos y lagos.
- [ ] Lluvia.
- [ ] Infantería estadounidense, rusa o alemana.
- [ ] En el editor, poder limitar el mapa a la Segunda Guerra, a la guerra moderna, o dejarlo mixto.
- [x] ~~Binoculares con aumento variable, que miran para donde canta el comandante.~~
- [x] ~~Que las averías del tanque del jugador afecten su manejo: oruga cortada, motor o transmisión rotos, torreta trabada, etc.~~
- [x] ~~Daño por choque, y un recuadro con el tanque propio visto desde arriba que muestra qué se dañó.~~
- [ ] Que la hora avance durante la partida, con un multiplicador de velocidad configurable en el editor.

## 11. Riesgos

| Riesgo | Qué hacemos |
|---|---|
| Control de Xbox en macOS: hay reportes de botones y gatillos mal mapeados | Se prueba en la fase 0. Plan B: el framework GameController de Apple |
| De cerca los tanques tienen mucho detalle (231.000 a 362.000 triángulos) | A la distancia ya se aligeran. Medir en la 3090; si no alcanza, simplificar primero las orugas |
| Destruir un Sherman con 2 cm resulta lento o frustrante | Se ajusta el reparto de integridad en la fase 6, no la perforación |
| Diferencias entre Metal y Vulkan/DX12 | Al retomar Windows: CI en las dos plataformas y prueba en la PC al cerrar cada fase |
| Bevy y sus plugins cambian de API | Versiones fijas y `Cargo.lock` en el repo. No se actualiza en medio de una fase |

## 12. Verificación

- `ballistics` y `armor`: tests unitarios contra las tablas de este archivo.
- `game`: tests de lógica sin ventana, y un modo que arma una escena fija y guarda una captura para revisar el
  aspecto sin jugar.
- Un cambio visual no está terminado hasta haber mirado una captura. Uno de manejo, hasta que Emi lo pruebe.

## 13. Fuentes

- Panzer II Ausf. C: <https://www.historyofwar.org/articles/weapons_panzer_II_ausf_A_B_C.html>,
  <https://en.wikipedia.org/wiki/Panzer_II>, <https://tank-afv.com/ww2/germany/Panzer-II.php>,
  <https://ww2-weapons.com/panzer-ii> (chapas agregadas) y <https://ww2db.com/vehicle_spec.php?q=c257> (techo y piso)
- KwK 30, munición y perforación: <https://en.wikipedia.org/wiki/2_cm_KwK_30>
- Binoculares: <https://ima-usa.com/products/original-german-wwii-hensoldt-wetzlar-6x30-dienstglass-binoculars>,
  <https://www.dehilster.info/docs/PeterAbrahams/milusarm.txt> (M3) y <https://peo360portfolio.com/product-details/product/191> (M22)
- Miras alemanas (TM-E 30-451, 1945): <https://lonesentry.com/blog/german-tank-and-armored-car-sights.html>
- Retícula: <https://panzerworld.com/german-armor-optics> y, sobre la TZF 5b,
  <https://lonesentry.com/articles/ttt08/coaxial-sighting-telescope.html>
- Tiger I: <https://panzerworld.com/pz-kpfw-tiger-ausf-e>, <https://id3486.securedata.net/fprado/armorsite/tiger1.htm>,
  <https://en.wikipedia.org/wiki/Tiger_I> y <https://en.wikipedia.org/wiki/8.8_cm_KwK_36>
- Sherman M4A1: <https://afvdatabase.com/usa/m4sherman.html>
- Abrams M1A2: <https://afvdatabase.com/usa/m1abrams.html> y <https://www.globalsecurity.org/military/systems/ground/m1-specs.htm>
- Munición de 120 mm: <https://en.wikipedia.org/wiki/M829>,
  <https://www.fbcinc.com/source/Northrop_Resources/120mm_M830A1.pdf>; las perforaciones salen de otro juego, ver `ammo/m256_120mm.ron`
- Cañón M3 de 75 mm: <https://www.theshermantank.com/wp-content/uploads/M3-gun-Data.pdf>
- Bala SmK: <https://en.wikipedia.org/wiki/K_bullet>
- Sidi Bou Zid: <https://en.wikipedia.org/wiki/Battle_of_Sidi_Bou_Zid>
- Estrellas: <http://tdc-www.harvard.edu/catalogs/bsc5.html>. Luna: <https://svs.gsfc.nasa.gov/4720/>
- Bevy 0.20: <https://bevy.org/news/bevy-0-20/>

Son en su mayoría fuentes secundarias. Si aparece un manual o tabla de tiro original, reemplaza a estos valores.
