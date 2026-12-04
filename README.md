# M-poly

KORG multi/polyの公開仕様を参考にした、Tauri 2 + Rustのスタンドアロン・アナログモデリングシンセサイザーです。UIには `web-components3D` の `simple` デザインを使用しています。日本語、英語、简体中文の表示を切り替えられます。

![macOSで動作するM-poly。オシレーター、出力メーター、演奏中の鍵盤を表示](docs/screenshots/m-poly-macos.png)

## 起動

macOSでRustとXcode Command Line Toolsが利用できる環境から実行します。

```sh
cargo run --release --manifest-path src-tauri/Cargo.toml --features custom-protocol
```

## 演奏と音色編集

- **演奏**　画面の37鍵、コンピューターキーボードの Z〜M列・Q〜U列、または設定で選んだCore MIDI入力を使います。Spaceはサステインペダルです。
- **音作り**　A〜Dから編集対象を選び、オシレーター、フィルター、モジュレーション、モーション、エフェクトを編集します。ノブは上下にドラッグするか数値を直接入力します。Shiftを押しながらドラッグすると微調整できます。レイヤーの発音は各レイヤーの電源ボタンで切り替えます。
- **ポリフォニック変調**　モジュレーションのマトリクスで「ポリ・アフタータッチ」をソースにし、たとえば「フィルター A」をターゲットにします。量を50より大きくすると、押圧した音のカットオフが上がります。対応MIDI鍵盤の押圧や、画面鍵盤をShiftを押しながら上にドラッグする操作で試せます。「チャンネル・アフタータッチ」は同じMIDIチャンネルの各音に作用します。
- **レイヤー巡回**　工場音色「Four Corners」では、鍵を弾くたびに発音するレイヤーが順に変わります。「Circuit Steps」はモーションとアルペジエーターを組み合わせています。
- **パネル**　編集パネル右上の ↗ で分離し、分離先の ▣ またはウインドウを閉じる操作でドックに戻します。出力パネル下の ∿ はネイティブのオシロスコープを開きます。
- **保存**　上部の ↓ で現在のパフォーマンスに名前を付けて保存します。保存した音色は音色メニューのユーザー欄から呼び出せます。音色と表示設定はmacOSのアプリデータフォルダ内の `performances.json` に保存します。

[設計調査・実装の対応表・ロードマップ](docs/design.md)

## DAWで使う（VST3・Audio Unit）

macOS用のVST3とAUv2をビルドします。VST3対応DAWでは `M-poly.vst3`、Logic ProやGarageBandなどのAudio Unit対応DAWでは `M-poly.component` をソフトウェア音源として読み込みます。MIDIでステレオ音源を演奏し、DAWの標準パラメータ画面で6種の内蔵プリセット、音量、カットオフ、レゾナンス、リバーブを操作できます。パラメータをDAWからオートメーションし、プロジェクトに保存できます。

```sh
./plugins/build-macos.sh
```

成果物は `plugins/target/macos-<アーキテクチャ>/` 内です。DAWと同じアーキテクチャでビルドしてください。既定はビルド環境と同じアーキテクチャです。別のアーキテクチャを選ぶ場合は対応するRustターゲットを追加し、`MPOLY_ARCH=arm64` または `MPOLY_ARCH=x86_64` を指定します。

| ファイル | macOSの配置先 |
| --- | --- |
| `M-poly.vst3` | `~/Library/Audio/Plug-Ins/VST3/` |
| `M-poly.component` | `~/Library/Audio/Plug-Ins/Components/` |

配置後はDAWでプラグインを再スキャンします。AUv2は `auval -v aumu Mply Mtsb` で検証できます。

プラグインはスタンドアロン版と同じRust音源を使用します。プラグイン形式への接続にはISCライセンスの[DISTRHO Plugin Framework](https://github.com/DISTRHO/DPF)を使用し、ビルド時に固定したリビジョンを取得します。

## Development

```sh
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo test --manifest-path src-tauri/Cargo.toml
```

Tauri embeds the static UI from `ui/` and uses the default output device through CPAL. The WebView requires no Node.js install or package build. Use the Tauri CLI v2 with `tauri build --bundles app` from the project root to generate a macOS application bundle.


UI transitions use the official [Anime.js 5.0.0 release](https://github.com/juliangarnier/anime/releases/tag/v5.0.0). The ESM bundle and its MIT license are embedded under `ui/vendor/` for use without a network connection. Decorative motion follows the operating system's reduced-motion setting.
