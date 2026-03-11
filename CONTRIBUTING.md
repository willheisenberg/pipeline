# Contributing

There are a couple of ways you can contribute to Pipeline. You can report bugs, propose changes and additions, directly contribute to the codebase, or translating.

## Reporting bugs / Proposing changes or additions

If you experience a bug, or you want to suggest some changes or additions within an app, you can open an issue in the [issue tracker](https://gitlab.com/schmiddi-on-mobile/pipeline/-/issues). However, we heavily encourage to check if there is an existing issue first. If there is an existing issue, please leave a thumbs up (👍).

## Building from source

### Prerequisites

Install the required system dependencies:

**Arch Linux:**
```bash
sudo pacman -S --needed meson gcc pkgconf gtk4 libclapper clapper rust cargo sqlite glib2 gobject-introspection libadwaita blueprint-compiler
```

**Fedora/RHEL:**
```bash
sudo dnf install meson gcc pkgconf-pcre gtk4 clapper-devel rust cargo sqlite glib2 gobject-introspection libadwaita blueprint-compiler
```

**Debian/Ubuntu:**
```bash
sudo apt install meson gcc pkg-config libgtk-4-dev libclapper-0.0-dev rustc cargo libsqlite3-dev libglib2.0-dev libgirepository1.0-dev libadwaita blueprint-compiler
```

### Building

The project uses Meson as its build system:

```bash
meson setup build
meson compile -C build
```

To run the application:

```bash
GSETTINGS_SCHEMA_DIR=build/data ./build/target/release/tubefeeder
```

## Submitting code

You can submit code by forking this project, editing the desired code and finally submitting a pull request.

## Translating

### Weblate

Use [Weblate](https://hosted.weblate.org/engage/schmiddi-on-mobile/) to translate Pipeline. Your changes will automatically be commited to the repository after some time.

### Manual

#### Prerequisites

The process of translating Pipeline is similar to submitting code. Start with forking the project. Then, clone the repository. And finally, install [Poedit](https://flathub.org/apps/details/net.poedit.Poedit).

Proceed to [A. Adding a new language](#a-adding-new-language) to add a new language, or [B. Translating an existing language](#b-translating-an-existing-language) to translate an existing language.

#### A. Adding a new language

Open Poedit, then press "Create new...". Navigate to the root of the repository. Navigate to `po` and click on `tubefeeder.pot`. Enter the locale you want to translate the program to save the file.

Once translated, click the "Save" button and save the file where `tubefeeder.pot` is located.

Proceed to [Submitting translations](#submitting-translations).

#### B. Translating an existing language

Open Poedit, then press "Browse files". Open the `po` file with the appropriate locale.

Once translated, click the "Save" button.

Proceed to [Submitting translations](#submitting-translations).

#### Submitting translations

Push the changes to GitLab and finally submit a pull request.
