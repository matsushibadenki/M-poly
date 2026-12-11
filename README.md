# M-poly

KORG multi/polyの公開仕様を参考にした、Rust製のアナログモデリングシンセサイザーです。macOSではTauri 2のスタンドアロン版と、VST3・Audio Unit（AUv2）のプラグイン版を使えます。UIには `web-components3D` の `simple` デザインを使用しています。日本語、英語、简体中文の表示を切り替えられます。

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

### オシレーター同期・ウェーブフォールド

- **ハード同期**　OSC 1が周期を終える時刻をサンプル内で求め、従属オシレーターの位相をリセットした際の段差を補正します。48 kHzでOSC 1を2.9 kHz、従属ノコギリ波を7.1 kHzにした試験では、非整数倍音成分のエネルギー比が従来比で約15 dB低下しました。
- **ウェーブフォールド**　正弦波フォールドの奇数次倍音をピッチに応じて調整します。低音域の波形を保ちながら、ナイキスト周波数付近の倍音を滑らかに減衰させ、高音域の折り返しを抑えます。

スタンドアロン版・VST3・AUv2で同じRust音源を使用します。

### ラダーフィルター（12・24 dB/oct）

スタンドアロン版のフィルタータブで、フィルター A・Bのモデルをそれぞれ「ラダー LP 12 dB/oct」「ラダー LP 24 dB/oct」から選べます。発音中の切り替えでは2つの出力を短くクロスフェードします。4段それぞれに非線形飽和を持たせ、レゾナンスの帰還を同じサンプル内で解きます。レゾナンスを最大付近まで上げると、入力をきっかけにカットオフ付近で自己発振します。

![macOS版M-polyのフィルター画面。フィルターAは12 dB/oct、Bは24 dB/oct](docs/screenshots/m-poly-filter-slopes.png)

176.4 kHz未満では2倍オーバーサンプリングで折り返しを抑え、直列・並列ルーティングで経路を合成する際は相対遅延を補正します。44.1、48、96、192 kHzで、2.4〜4.8 kHzの阻止帯域における両モードの減衰を検証しました。

既存プリセットと保存済み音色を読み込めます。ラダーを使う音色には新しい飽和・共振特性が反映されます。VST3とAUv2も同じフィルター処理を使います。

[設計調査・実装の対応表・ロードマップ](docs/design.md)

## DAWで使う（VST3・Audio Unit）

macOS用のVST3とAUv2をビルドします。VST3対応DAWでは `M-poly.vst3`、Logic ProやGarageBandなどのAudio Unit対応DAWでは `M-poly.component` をソフトウェア音源として読み込みます。MIDIでステレオ音源を演奏し、DAWの標準パラメータ画面で6種の内蔵プリセット、音量、カットオフ、レゾナンス、リバーブを操作できます。パラメータをDAWからオートメーションし、プロジェクトに保存できます。

`Filter A Model` と `Filter B Model` で、各レイヤーの対応するフィルターを指定したラダーに切り替えます。値が数値で表示される場合は、0がプリセットのモデル、1が12 dB/oct、2が24 dB/octです。

```sh
./plugins/build-macos.sh
```

成果物は `plugins/target/macos-<アーキテクチャ>/` 内です。DAWと同じアーキテクチャでビルドしてください。既定はビルド環境と同じアーキテクチャです。別のアーキテクチャを選ぶ場合は対応するRustターゲットを追加し、`MPOLY_ARCH=arm64` または `MPOLY_ARCH=x86_64` を指定します。

| ファイル | macOSの配置先 |
| --- | --- |
| `M-poly.vst3` | `~/Library/Audio/Plug-Ins/VST3/` |
| `M-poly.component` | `~/Library/Audio/Plug-Ins/Components/` |

配置後はDAWでプラグインを再スキャンします。VST3はApple SiliconとRosetta上でMIDI発音を確認しました。AUv2はApple SiliconでAppleの検証ツールに合格しています。AUv2の検証コマンドは `auval -strict -v aumu Mply Mtsb` です。

プラグインはスタンドアロン版と同じRust音源を使用します。プラグイン形式への接続にはISCライセンスの[DISTRHO Plugin Framework](https://github.com/DISTRHO/DPF)を使用し、ビルド時に固定したリビジョンを取得します。

## CPU計測

Apple Siliconの開発環境で、4レイヤーに8音を重ねた32ボイスを128フレーム単位で約1秒分処理しました。表は初期化とウォームアップを含むプロセスCPU時間です。

| 32ボイス時の条件 | 変更前 | 変更後 |
| --- | ---: | ---: |
| 48 kHz・通常音色 | 0.52秒 | 0.51秒 |
| 48 kHz・同期＋ウェーブフォールド | 0.62秒 | 0.58秒 |
| 192 kHz・同期＋ウェーブフォールド | 1.83秒 | 1.67秒 |

音声出力・変調に使われない非同期発振器は位相だけを進め、波形計算を省きます。192 kHzの高負荷条件ではCPU時間が実時間の予算を上回り、引き続き負荷削減の優先項目です。

以下のコマンドは、44.1〜192 kHzでブロック処理の経過時間と95パーセンタイル（`p95`）を表示します。ブロックの経過時間には、測定時に並行して動作する処理の影響も含まれます。

```sh
cargo run --release --locked --manifest-path plugins/Cargo.toml --example voice_budget
```

## Development

```sh
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo test --manifest-path src-tauri/Cargo.toml
```

Tauri embeds the static UI from `ui/` and uses the default output device through CPAL. The WebView requires no Node.js install or package build. Use the Tauri CLI v2 with `tauri build --bundles app` from the project root to generate a macOS application bundle.


UI transitions use the official [Anime.js 5.0.0 release](https://github.com/juliangarnier/anime/releases/tag/v5.0.0). The ESM bundle and its MIT license are embedded under `ui/vendor/` for use without a network connection. Decorative motion follows the operating system's reduced-motion setting.
