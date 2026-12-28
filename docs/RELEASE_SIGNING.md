# Android Release Signing Setup

This repository supports stable, signed Android release APKs via GitHub Actions Secrets so you do not commit any keystore or password to git.

## 1. Generate a Release Keystore (Local PowerShell)

Run this **outside** the repository folder (so it can never be committed accidentally):

```powershell
mkdir "$HOME\mirrora-keys" -Force
keytool -genkeypair -v `
  -keystore "$HOME\mirrora-keys\mirrora-release.jks" `
  -keyalg RSA -keysize 4096 -validity 10000 `
  -alias mirrora
```

Store a backup copy of `mirrora-release.jks` and your passwords somewhere safe (password manager).

## 2. Base64-Encode the Keystore

```powershell
[Convert]::ToBase64String([IO.File]::ReadAllBytes("$HOME\mirrora-keys\mirrora-release.jks")) | Set-Clipboard
```

## 3. Add GitHub Actions Secrets

Open **Settings → Secrets and variables → Actions → New repository secret** in:
`https://github.com/pjraowarrior021-gif/mirrora/settings/secrets/actions`

| Secret Name | Value |
| :--- | :--- |
| `ANDROID_KEYSTORE_BASE64` | Paste the base64 output from step 2 |
| `ANDROID_KEYSTORE_PASSWORD` | Your keystore password |
| `ANDROID_KEY_ALIAS` | `mirrora` (or the alias you chose) |
| `ANDROID_KEY_PASSWORD` | Your key password |

## 4. Trigger a Signed Release

Once the 4 secrets are added, push a new tag (e.g., `v0.4.1`) or run **Release Multi-Platform Installers** manually from **Actions**. The workflow automatically switches from `assembleDebug` to `assembleRelease`, signs the APK with your stable key, and deletes the temporary keystore file after the step completes.

## 5. Reduce Google Play Protect Warnings

After downloading your signed release APK, you can submit it to Google's official Play Protect review form so Google associates your developer signing key with MIRRORA:
`https://support.google.com/googleplay/android-developer/contact/protectappeals`
