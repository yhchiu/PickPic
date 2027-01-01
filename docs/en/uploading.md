# Uploading

**English** | [繁體中文](../zh-TW/uploading.md)

PickPic never uploads anything by default. Once you pick a destination on the **Upload** page (or per [workflow](workflows.md)), captures can be uploaded automatically and the resulting URL copied to your clipboard.

Supported destinations:

- **Your own server**: SFTP, FTPS, FTP, and Amazon S3 or S3-compatible object storage.
- **Imgur**
- **ShareX custom uploaders** (`.sxcu`)

## Uploading to your own server

![Server upload settings](../images/en/upload.png)

Open the **Upload** page and click **Add a server (SFTP, FTP, S3)…**. You can add multiple servers and assign different ones to different workflows.

| Field | Description |
|---|---|
| **Folder** | Starting with `/` is relative to the filesystem root; otherwise relative to the login directory. Missing directories are created automatically. |
| **Subfolder**, **File name** | Supports the same [file name tokens](saving.md#file-name-patterns) such as `%y-%mo`. Leave **File name** empty to keep the original name. |
| **Public URL** | The public web address corresponding to **Folder**, used to build the shareable link. When left blank, PickPic copies the `sftp://` / `ftp://` location or S3 object URL. |

Security and behavior:

- **Test connection**: uploads a small test file and removes it; if a **Public URL** is filled in, it also verifies that the link is reachable.
- **First connection**: you are asked to verify the server's host key or certificate fingerprint against the one from your administrator. If the fingerprint ever changes later, PickPic refuses to connect until you clear the saved fingerprint in settings. FTPS certificates signed by a recognized CA do not prompt.
- **Passwords**: never written to `settings.toml`. If left blank, PickPic prompts when needed. After a successful login, Windows encrypts the password in your settings folder (readable only by the same user on the same machine via DPAPI), and Linux stores it in your desktop keyring (GNOME Keyring, newer KDE Wallet, or KeePassXC; memory-only until exit if no keyring is available).
- **SFTP login**: password, private key file (with optional passphrase; only the file path is stored, the key is not copied), or keys from `ssh-agent` / Pageant.
- **FTP warning**: plain FTP is unencrypted; passwords and files can be read in transit. Prefer **FTPS** or **SFTP** whenever the server supports them.
- **Overwriting**: existing files on the server with the same name are overwritten. Add `%ra{8}` or a timestamp to the file name pattern if you want unique names.
- **Failure safety**: if an upload fails or a prompt is cancelled, your local file stays untouched and can be uploaded again from **History**.
- **Automatic captures**: [timed automatic capture](tools.md#timed-automatic-capture) signs in once before starting so prompts are answered up front and never interrupt the run.
- **Size limit**: single files uploaded to S3 are limited to 5 GB.

## Ask before uploading

![Ask before uploading dialog](../images/en/ask.png)

Check **Ask before uploading** beneath **Upload and copy the link** on the **Capture** page to review each capture and its destination before sending. Off by default; workflows with their own after-capture settings can enable or disable it independently.

- Click **Upload** or press `Ctrl+Enter` to send. Plain `Enter` does nothing so an extra key press while selecting a region cannot upload by mistake.
- The dropdown beside **Upload** lets you switch the destination for this upload only.
- Clicking **Cancel** (`Esc`) or closing the window skips the upload while keeping any saved file and history entry so you can still upload it later. If the capture was not saved to disk, the window warns you that cancelling will discard it.
- Works for recordings too: GIFs preview the first frame; MP4s show file name and size with an **Open the file** button to play it first.
- Clicking **Upload** in the editor or **History**, or running `pickpic upload`, sends immediately without asking.
- [Automatic captures](tools.md#timed-automatic-capture) upload without asking.

## Uploading text and the clipboard

Run **Upload text or the clipboard** (from the **Upload** page, the system tray, a hotkey, or `pickpic upload-clipboard`) to preview files, images, or text currently on your clipboard before sending.

- Requires clicking **Upload** (`Ctrl+Enter`) so sensitive text like passwords is never uploaded unintentionally.
- You can edit the text, type new text, or paste right in the window. If the clipboard holds multiple kinds of content, switch between them at the top.
- Switch the destination for this one upload using the dropdown at the bottom.
- Text is uploaded as a `.txt` file, unless a ShareX custom uploader defines a text input field (`{input}`), in which case it is sent directly as text.
- Imgur accepts images only; folders cannot be uploaded.

## Upload progress and cancellation

![Upload progress panel](../images/en/progress.png)

While uploading, a floating panel in the bottom-right corner displays each file's progress, transfer speed, and remaining time, with a **Cancel** button.

- Clicking **Hide** keeps uploads running; progress also appears at the bottom of the main window.
- During a capture or recording, the panel hides automatically so it is never captured on screen.
- **No half-uploaded files**: cancelling removes the partial file on FTP and SFTP; other services only accept complete uploads. If the server does not respond, PickPic warns that deletion could not be confirmed.
- **Overwrite note**: cancelling does not restore an older file of the same name on FTP/SFTP (which overwrite as upload begins); S3 only replaces the object after the full upload finishes.
- **Already sent**: if the file has finished transmitting, PickPic still deletes it from your own server; web hosts like Imgur may be too late to cancel, in which case the URL is recorded in **History** without copying it to the clipboard.
- **Quitting vs closing**: choosing **Quit** cancels active uploads. Closing only the main window lets active uploads finish first.
- Under Wayland, upload progress is shown in the main window rather than a corner panel.
