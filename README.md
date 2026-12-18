<p align="center"><img src="res/ectocrono.png" width="128" alt="EctoCrono"></p>

# EctoCrono

Cronómetro ligero y siempre visible para **Phasmophobia**: mide cacerías, el tiempo desde el incienso y el enfriamiento entre cacerías sin salir del juego.

- **No estorba:** se dibuja encima del juego y los clics lo atraviesan. Solo se puede mover cuando lo desbloqueas desde su ícono en la bandeja de Windows (junto al reloj).
- **Teclas globales que no se roban la tecla:** el juego la sigue recibiendo. Funcionan aunque estés corriendo (Mayús) o agachado (Ctrl).
- **Configurable:** temporizadores propios, cuenta hacia arriba o regresiva, marcas, colores, tamaño, fuente, opacidad, sonidos.
- **Ligero:** un solo `.exe` (~4 MB), sin instalar nada. Mientras juegas usa ~19 MB de RAM, dibuja por procesador (no usa la tarjeta de video) y solo cuando cambia un número. La ventana de configuración es un proceso aparte que solo existe mientras está abierta.

## Descargar

Baja `EctoCrono.exe` de la [última versión](https://github.com/NiubyYT/EctoCrono/releases/latest) y ábrelo. No necesita instalación. Aparece un fantasma en la bandeja de Windows: **clic** para configurar, **clic derecho** para el menú.

> Windows SmartScreen puede avisar porque el programa no está firmado: «Más información» → «Ejecutar de todas formas».

## Temporizadores predeterminados

| Temporizador | Tipo | Iniciar / reiniciar | Detener | Para qué |
|---|---|---|---|---|
| Cacería | Cronómetro | `Num 1` | `Num 4` | Cuánto dura la cacería. Al detenerlo arranca el enfriamiento. |
| Incienso | Cronómetro con marcas | `Num 2` | `Num 5` | Tiempo desde el incienso. Avisa a los 60 s (Demon), 90 s (normal) y 180 s (Spirit). |
| Enfriamiento | Cuenta regresiva de 25 s | `Num 3` | `Num 6` | Tiempo mínimo entre cacerías. |

- `Num 9` muestra u oculta todo · `Num 0` detiene todos.
- **Detener** una vez congela el tiempo; otra vez lo pone en cero.
- Si pones la misma tecla para iniciar y detener, esa tecla alterna.
- Todo se cambia en la configuración. Los tiempos del juego cambian con las actualizaciones: ajústalos si hace falta.

## Configuración

<p align="center"><img src="docs/configuracion.png" width="49%" alt="Temporizadores"> <img src="docs/apariencia.png" width="49%" alt="Apariencia"></p>

- **Marcas** (cronómetros): avisan cuando pasa cierto tiempo, por ejemplo 60 s «Demon», 90 s «Normal», 180 s «Spirit».
- **Teclas:** pulsa el botón de la tecla y luego la tecla que quieras (Esc cancela).
- **Al detener o terminar, iniciar:** encadena temporizadores (cacería → enfriamiento).
- **Mover en pantalla:** desbloquea el cronómetro para arrastrarlo; la rueda del mouse cambia el tamaño.
- **Ocultar de capturas:** OBS, Discord y las capturas de pantalla no lo ven (útil si ya tienes tu propio cronómetro en el directo).
- **Iniciar con Windows**, solo los activos, décimas de segundo, opacidad del fondo y fuente.

La configuración se guarda en `%APPDATA%\EctoCrono\config.ini`. Si pones un `config.ini` junto al `.exe`, usa ese (modo portátil).

## Si no se ve encima del juego

Pon el juego en **Ventana sin bordes** (*Borderless* / *Fullscreen Window*). En pantalla completa exclusiva Windows no deja dibujar nada encima.

Si el juego corre como administrador, EctoCrono también tiene que abrirse como administrador para recibir las teclas.

## Compilar

Requiere [Rust](https://rustup.rs) y las herramientas de compilación de Visual Studio (MSVC).

```powershell
cargo build --release
```

El ejecutable queda en `target\release\ectocrono.exe`. El cronómetro usa Win32 + GDI+ a través de [`windows-sys`](https://crates.io/crates/windows-sys); la configuración, [egui](https://github.com/emilk/egui). Sin Electron ni navegador incrustado.

---

Proyecto de fans, sin relación con Kinetic Games. Phasmophobia es una marca de sus dueños. Licencia [MIT](LICENSE).
