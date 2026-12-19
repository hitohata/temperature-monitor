# temperature-monitor

LinuxのCPU・HDD・SSD温度を1回取得し、MQTTでHome Assistantへ送信するRust CLIです。

- CPU は `/sys/class/hwmon` から Intel `coretemp` の Package id、AMD `k10temp` の Tctl/Tdie を自動検出します。
- ディスクは `smartctl -a -j` の `temperature.current` を読み取ります。複数ディスクに対応します。
- Home Assistant MQTT Discoveryにより、マシン単位のデバイスと温度センサーを自動登録します。
- 温度取得に失敗したセンサーは警告を出してスキップします。全センサーの取得失敗やMQTT送信失敗時は終了コード1を返します。

## 設定

[config.example.toml](config.example.toml) をコピーして設定します。

```toml
[mqtt]
host = "192.168.50.2"
username = "temperature-monitor"
password_file = "/etc/temperature-monitor/mqtt-password"

[sensors]
cpu = true

[[sensors.disks]]
id = "ata-EXAMPLE_SERIAL"
name = "Data HDD"
```

ディスクのIDは `ls -l /dev/disk/by-id/` で確認し、パーティションを表す `-part1` 等が付かないディスク全体の名前を指定してください。USB接続などでSMARTが自動判定できない場合は `device_type = "sat"` 等を追加できます。同じディスクを複数の別名で指定すると別センサーになるため、IDは1つ選んで固定してください。

マシンIDは既定で `/etc/machine-id`、表示名はホスト名です。複製したOSイメージで machine-id が重複する場合は、`[machine]` の `id` に一意の値を指定してください。ディスクのIDとCPUの物理デバイスパス・ラベルからセンサーIDを生成するため、`hwmonN` や `/dev/sdX` の変化ではIDが変わりません。

TLSは `tls = true` を指定します。既定ポートはTLS有効時8883、無効時1883です。システムの信頼済みCAを使用し、プライベートCAは `ca_file` で指定できます。接続先ホスト名またはIPがサーバー証明書と一致する必要があります。パスワードはファイルまたはTOML内に設定でき、ファイルは root のみ読み取れる権限にしてください。認証情報を含む設定ファイルをGitに追加しないでください。

## ビルド

```sh
# Nix (x86_64-linux / aarch64-linux)
nix build
./result/bin/temperature-monitor --help

# Rust開発環境
nix develop
cargo test --locked
cargo build --release --locked
```

`nix build` は musl 静的リンク版を作成します。同じCPUアーキテクチャのLinuxに `result/bin/temperature-monitor` をコピーして利用できます。実行時にRustのインストールは不要です。`nix build .#native` でNixOS向けの通常のNixパッケージも作成できます。

## Debian / OpenMediaVault

対象マシンに静的リンク版バイナリとリポジトリの `deploy/debian/`、設定例を用意します。

```sh
sudo apt update
sudo apt install smartmontools ca-certificates
sudo install -m 0755 result/bin/temperature-monitor /usr/local/bin/temperature-monitor
sudo install -d -m 0700 /etc/temperature-monitor
sudo install -m 0600 config.example.toml /etc/temperature-monitor/config.toml
sudoedit /etc/temperature-monitor/config.toml
# password_file を使用する場合はファイルを作成し、権限を0600にする
sudo /usr/local/bin/temperature-monitor --config /etc/temperature-monitor/config.toml
sudo install -m 0644 deploy/debian/temperature-monitor.{service,timer} /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now temperature-monitor.timer
```

## NixOS

システムflakeに入力を追加し、NixOSの `modules` に `temperature-monitor.nixosModules.default` を追加します。

```nix
inputs.temperature-monitor.url = "github:hitohata/temperature-monitor";
```

```nix
services.temperature-monitor = {
  enable = true;
  configFile = "/etc/temperature-monitor/config.toml";
  # interval = "5min";
};
```

設定ファイルは実行時に参照するため、秘密情報をNix storeに入れる必要はありません。Debianと同様に `/etc/temperature-monitor/config.toml` を作成し、パスワードファイルを用意してから `sudo nixos-rebuild switch --flake .` を実行します。smartmontoolsはサービスのPATHに追加されます。SMART情報の読み取り権限を確保するため、両OSでサービスはrootとして実行されます。

## 運用

```sh
sudo systemctl start temperature-monitor.service
sudo journalctl -u temperature-monitor.service -n 50
systemctl list-timers temperature-monitor.timer
```

Home AssistantでMQTT統合を有効にし、ブローカーの認証・アクセス制御で以下のトピックへのpublishを許可してください。

- `homeassistant/sensor/+/+/config`
- `temperature-monitor/+/+/state`

Discovery設定はretain付き、温度値はretainなしでQoS 1送信します。初回はHome Assistantの購読開始タイミングによって次回起動時に値が反映される場合があります。既定で15分 (`expire_after = 900`) 更新されないセンサーは利用不可になるため、長時間の障害を確認できます。5分間隔を変更する場合はこの設定も調整してください。

監視対象を削除する場合はHome Assistantで該当センサーを削除するため、そのセンサーのDiscoveryトピックに空のretainメッセージを送信してください。

参考: [Home Assistant MQTT](https://www.home-assistant.io/integrations/mqtt/) / [MQTT Sensor](https://www.home-assistant.io/integrations/sensor.mqtt/)
