# Recovery key

One key for the day you forget a password. It gets back the password of every repository it covers, and lets you into KopiaLens again. It's optional: you can skip it, leave out single repositories, or turn it off at any time.

Without a recovery key, nobody can recover a forgotten repository password, not kopia and not KopiaLens.

## What it opens, and what it doesn't

The key opens:

- **your repositories**: it gives back the password of each one it covers.
- **KopiaLens**: it resets your sign-in password and unlocks [KopiaLens's encrypted data](encryption.md).
- **a copy of KopiaLens's data**: on a new computer, the [copy folder](indexing.md#copies-of-kopialenss-data) and the key bring back your settings, repositories, and indexes.

It can't open:

- **Backblaze Personal Backup**, which has a private encryption key of its own.
- **your account at a cloud storage provider**. To reach a repository in the cloud from a new computer, you also need its login.
- **a repository you only reach through a kopia server**. The password belongs to that server.

## Create a key

First-time setup offers a key after you protect KopiaLens. Later, use **Settings → Recovery key → Create recovery key…**.

1. Enter your KopiaLens password. If KopiaLens has none, enter the password of each repository the key should open.
2. Keep the key: **Copy** it into a password manager, **Print…** it, or **Save as a file…**.
3. Type its last 4 characters. The key counts from then on, and it's never shown again.

Keep it away from this computer. Anyone who has it can sign in to KopiaLens, and can open your backups if they can reach them.

**The file is as secret as your passwords.** It holds the key together with the locked passwords, so it works on its own, even if everything else is gone. The printed page has the key and the names and places of your repositories, but no passwords.

New repositories and changed passwords are added to the key by themselves. If KopiaLens has no password of its own, enter each new repository's password once in **Settings → Recovery key**.

## What is covered

**Settings → Recovery key** lists KopiaLens and every repository:

| It says | What it means |
|---|---|
| **covered** | The locked password is in the repository itself, or in your copy folder on another disk. The key works even if this computer fails. |
| **only on this computer** | The key works here, but not if this computer fails. Select **Allow…** to put the locked password into the repository. |
| **not covered** | KopiaLens doesn't know the password, or it was changed in another program. Select **Enter password…**. |
| **left out** | You left it out. |
| **own key** | This repository has a key of its own. |

The menu on each row gives a repository its own key, leaves it out, or takes it in again.

### The file in your repository

KopiaLens keeps the locked password as one small file beside your backups, named `kopialens-key-` and six letters. It changes nothing about your backups, and kopia ignores it. Only your key opens it.

If KopiaLens runs a repository's backups or created the repository, it adds the file by itself. Everywhere else it asks first.

## Use the key

- **Forgot a repository password**: select **Use recovery key** wherever a repository's password is asked for. KopiaLens shows the password, and you can keep it or set a new one.
- **Forgot the KopiaLens password**: select **Forgot password?** on the sign-in page. Every other device is signed out, and KopiaLens shows an alert.
- **KopiaLens is locked**: select **Use recovery key** on the unlock box.
- **A new computer, with a copy folder**: select **Go on from the copy** on the first page, and enter the key. See [Go on from a copy](indexing.md#go-on-from-a-copy).
- **A new computer, without one**: connect to the repository and select **Use recovery key**. If the repository is on a drive, the key is enough. For cloud storage, also choose the file you saved with the key.

If you have several computers, use the same key on all of them: choose **I already have a key…** instead of creating another one.

## Check that you have it

A key that was written down wrongly is usually noticed when it's too late. **Check my key…** tries the key on everything it covers and says what it opens. It also saves a new file, with the passwords as they are now.

## Lost the key, or someone else may have it

Select **New key…** in **Settings → Recovery key**.

- **I can't find the old one**: you get a new key, and the old one stops working. Your passwords stay the same.
- **Someone else may have it**: you also set a new password for each repository. KopiaUI and other computers that use the repositories need the new passwords to go on.

**What a new password can't undo.** Kopia encrypts a repository with a key that never changes, and the password only protects that key. Someone who had your recovery key and could read your backup storage may have copied it already. A new password stops everyone who hasn't. If someone may have copied it, only a new repository is safe. The same is true for any leaked repository password.

If you keep a second copy of a repository, for example with `kopia repository sync-to`, it still holds the old locked password. Delete the files whose names start with `kopialens-key-` there.

## Turn it off

**Turn off recovery key…** deletes the locked passwords everywhere KopiaLens can reach, and names the repositories it can't. Your passwords stay the same.

## A key from an earlier version

Keys from before opened KopiaLens only, not your backups. They keep working until you create a new one.

## Without KopiaLens

The locked passwords are in the open [age](https://age-encryption.org) format, so you can open them without KopiaLens. You need the `age` program, version 1.3 or newer.

**With the saved file**: it holds the key as `age` takes it, in the line that starts with `AGE-SECRET-KEY-PQ-`. Copy that line into a file called `key.txt`, and one of the blocks (with its BEGIN and END lines) into `locked.txt`. Then run:

```
age --decrypt --identity key.txt locked.txt
```

It prints a line with the repository's ID and its password. The small file from the repository opens the same way.

**With only the key's 32 letters and digits**: the `age` key is worked out from them. Take the 32 characters in capitals, without dashes, and use them as the input of HKDF-SHA256 with no salt, `kopialens recovery key v1` as the info, and a length of 32 bytes. Write the result in Bech32 with the prefix `AGE-SECRET-KEY-PQ-`, in capitals.

To check your steps: `0123456789ABCDEFGHJKMNPQRSTVPZFE` gives `AGE-SECRET-KEY-PQ-1ML3UJS5J5JSZKH0CV0GP45FPU94UQNLKND92VELLD72A8G5TU0TSHKQ7DD`.

## How it's kept safe

- KopiaLens doesn't keep the key. It keeps a second half that can only lock, so it can add new passwords but never open them again.
- A password from the key is only used for the repository it was locked for.
- Creating a key, replacing it, and turning it off ask for your KopiaLens password, even when you're signed in.
- API tokens can't use the key.

## Related

- [Encryption](encryption.md)
- [Sign-in and your account](sign-in.md)
- [Copies of KopiaLens's data](indexing.md#copies-of-kopialenss-data)
