SHELL := pwsh.exe
.SHELLFLAGS := -NoProfile -ExecutionPolicy Bypass -Command
.DEFAULT_GOAL := help

CARGO_MANIFEST := src-tauri/Cargo.toml
CONFIG ?= Debug
VERSION ?=
TITLE ?= NotifyVox テスト
BODY ?= 通知の読み上げテストです。

.PHONY: help install dev build-ui build build-release register dev-run run unregister toast typecheck lint fmt test check cert package clean

help:
	@Write-Host "NotifyVox 開発・配布 Makefile" -ForegroundColor Cyan
	@Write-Host ""
	@Write-Host "  make install         npm 依存関係をインストール"
	@Write-Host "  make dev             Vite ホットリロード付き UI 開発起動 (非パッケージ)"
	@Write-Host "  make build-ui        フロントエンドのみビルド (tsc + vite build)"
	@Write-Host "  make build           UI + Rust バックエンドを Debug ビルド (custom-protocol)"
	@Write-Host "  make build-release   UI + Rust バックエンドを Release ビルド (custom-protocol)"
	@Write-Host "  make register        開発用 MSIX loose layout 登録のみ (CONFIG=Debug|Release)"
	@Write-Host "  make dev-run         ビルド -> MSIX 再登録 -> 起動 (CONFIG=Debug|Release)"
	@Write-Host "  make run             登録済み NotifyVox.Dev を即起動 (未登録時は dev-run)"
	@Write-Host "  make unregister      開発用 MSIX 登録を解除"
	@Write-Host "  make toast           テスト用トースト通知を発行 (TITLE=..., BODY=...)"
	@Write-Host "  make typecheck       TypeScript 型チェック (tsc --noEmit)"
	@Write-Host "  make lint            Rust Clippy チェック (-D warnings)"
	@Write-Host "  make fmt             Rust コードフォーマット (cargo fmt)"
	@Write-Host "  make test            Rust 単体テスト実行 (cargo test)"
	@Write-Host "  make check           typecheck -> lint -> test を一括実行"
	@Write-Host "  make cert            配布 MSIX 署名用の自己署名証明書 (.pfx) を生成"
	@Write-Host "  make package         配布用署名済み MSIX + ZIP を生成 (VERSION=v0.2.0 等)"
	@Write-Host "  make clean           ビルド出力・ステージング領域をクリーンアップ"

install:
	npm install

dev:
	npm run tauri dev

build-ui:
	npm run build

build: build-ui
	cargo build --manifest-path $(CARGO_MANIFEST) --features custom-protocol

build-release: build-ui
	cargo build --manifest-path $(CARGO_MANIFEST) --release --features custom-protocol

register:
	pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/register-dev.ps1 -Configuration $(CONFIG)

dev-run:
	pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/register-dev.ps1 -Configuration $(CONFIG) -Launch

run:
	$$pkg = Get-AppxPackage -Name 'NotifyVox.Dev'; if ($$pkg) { Start-Process "shell:AppsFolder\$$($$pkg.PackageFamilyName)!NotifyVox" } else { pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/register-dev.ps1 -Launch }

unregister:
	pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/register-dev.ps1 -Unregister

toast:
	powershell.exe -NoProfile -File scripts/send-test-toast.ps1 -Title '$(TITLE)' -Body '$(BODY)'

typecheck:
	npm run typecheck

lint:
	cargo clippy --manifest-path $(CARGO_MANIFEST) --all-targets -- -D warnings

fmt:
	cargo fmt --manifest-path $(CARGO_MANIFEST)

test:
	cargo test --manifest-path $(CARGO_MANIFEST)

check: typecheck lint test

cert:
	pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/new-signing-cert.ps1

package:
	if ([string]::IsNullOrWhiteSpace('$(VERSION)')) { pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/package-msix.ps1 } else { pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/package-msix.ps1 -Version '$(VERSION)' }

clean:
	foreach ($$d in @('dist', 'artifacts', 'src-tauri/target/msix-dev')) { if (Test-Path -LiteralPath $$d) { Remove-Item -LiteralPath $$d -Recurse -Force } }
	cargo clean --manifest-path $(CARGO_MANIFEST)
