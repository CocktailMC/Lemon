Name:           cocktail-lemon
Version:        %{lemon_version}
Release:        1
Summary:        Minecraft Java Edition launcher by CocktailMC
Vendor:         CocktailMC
License:        Apache-2.0 AND OFL-1.1 AND Zlib
URL:            https://github.com/CocktailMC/Lemon
ExclusiveArch:  x86_64 aarch64
Requires:       fontconfig, xdg-utils, ca-certificates, vulkan-loader, libX11, libXext, libXcursor, libXi, libXfixes, libXrandr, libXScrnSaver, libxkbcommon, libwayland-client, libwayland-cursor, libwayland-egl
Recommends:     keyutils, wqy-microhei-fonts

# These libraries are private to the launcher. Do not advertise them to the system.
%global _build_id_links none
%global __provides_exclude_from ^/usr/lib/cocktail-lemon/.*$
%global __requires_exclude ^lib(lemon_ui|tessel|SDL3|SDL3_ttf)\\.so.*
%global debug_package %{nil}

%description
Cocktail Lemon manages Minecraft Java Edition instances, loaders and resources
with a native Tessel interface for X11 and Wayland.

%install
mkdir -p %{buildroot}
cp -a %{lemon_root}/usr %{buildroot}/

%files
/usr/bin/cocktail-lemon
/usr/lib/cocktail-lemon
/usr/share/applications/io.github.CocktailMC.Lemon.desktop
/usr/share/icons/hicolor/*/apps/io.github.CocktailMC.Lemon.*
/usr/share/doc/cocktail-lemon
