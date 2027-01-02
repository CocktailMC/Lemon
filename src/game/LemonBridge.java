package lemon.crac;

import java.io.DataInputStream;
import java.lang.reflect.InvocationTargetException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Locale;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import java.util.jar.JarFile;
import jdk.crac.Context;
import jdk.crac.Core;
import jdk.crac.Resource;

// C1 boundary. Minecraft classes must be defined by Knot/ModLauncher after
// restore; defining them here would bypass transformation and module isolation.
@SuppressWarnings("deprecation")
public final class LemonBridge implements Resource {
    private final Thread owner = Thread.currentThread();
    private final Class<?> entry;
    private volatile boolean restored;

    private LemonBridge(String name) throws Exception {
        var loader = ClassLoader.getSystemClassLoader();
        entry = Class.forName(name, false, loader);
        // Open loader metadata in a bounded worker and join it before CRaC.
        // Never run mod initializers or inspect worlds before the checkpoint.
        try (var worker = Executors.newSingleThreadExecutor()) {
            worker.submit(() -> {
                var source = entry.getProtectionDomain().getCodeSource().getLocation();
                try (var jar = new JarFile(Path.of(source.toURI()).toFile())) {
                    jar.getManifest();
                    var files = jar.entries();
                    String prefix = name.startsWith("net.fabricmc.")
                        ? "net/fabricmc/loader/" : "cpw/mods/bootstraplauncher/";
                    int count = 0;
                    while (files.hasMoreElements() && count < 512) {
                        String file = files.nextElement().getName();
                        if (!file.startsWith(prefix) || !file.endsWith(".class")) continue;
                        try {
                            Class.forName(file.substring(0, file.length() - 6).replace('/', '.'), false, loader);
                            count++;
                        } catch (LinkageError | ClassNotFoundException optional) {
                            // Optional integrations may require a different class loader.
                        }
                    }
                }
                return null;
            }).get(30, TimeUnit.SECONDS);
        }
    }

    @Override
    public void beforeCheckpoint(Context<? extends Resource> context) throws Exception {
        if (restored || !owner.isAlive()) throw new IllegalStateException("Not at C1");
        for (Thread t : Thread.getAllStackTraces().keySet()) {
            if (t != owner && t != Thread.currentThread() && !t.isDaemon() && t.isAlive())
                throw new IllegalStateException("Unexpected worker: " + t.getName());
        }
        // A modded early display may have created a context before mod setup.
        // Refuse that state rather than serializing native driver handles.
        if (nativeLoaded()) throw new IllegalStateException("Graphics or audio already active");
    }

    private static boolean nativeLoaded() throws Exception {
        try (var maps = Files.lines(Path.of("/proc/self/maps"))) {
            return maps.map(s -> s.toLowerCase(Locale.ROOT)).anyMatch(s -> s.contains("/libglfw")
                    || s.contains("/libopenal") || s.contains("/liblwjgl")
                    || s.contains("/libglx") || s.contains("/libopengl")
                    || s.contains("/libvulkan") || s.contains("/libsdl"));
        }
    }

    @Override
    public void afterRestore(Context<? extends Resource> context) {
        restored = true;
    }

    // These samples are diagnostic evidence, never permission to checkpoint.
    private static boolean modInitialization(StackTraceElement frame) {
        String cls = frame.getClassName();
        return (cls.equals("net.fabricmc.loader.impl.FabricLoaderImpl")
                && frame.getMethodName().equals("invokeEntrypoints"))
            || (cls.equals("net.neoforged.fml.javafmlmod.FMLModContainer")
                && frame.getMethodName().equals("constructMod"));
    }

    private static boolean presenting(StackTraceElement frame) {
        if (!frame.getClassName().startsWith("org.lwjgl.")) return false;
        String method = frame.getMethodName();
        return method.contains("glfwSwapBuffers") || method.contains("vkQueuePresentKHR")
            || method.contains("SDL_GL_SwapWindow");
    }

    private static void trace(long start, String event) {
        System.err.println("[Lemon Bridge] +" + (System.nanoTime() - start) / 1_000_000 + "ms " + event);
    }

    private void observe(Path ipc, boolean diagnose) {
        long start = System.nanoTime();
        boolean nativeSeen = false, modsSeen = false, frameSeen = false;
        Thread render = owner;
        try {
            for (int i = 0; i < 1200; i++) {
                Thread.sleep(250);
                if (diagnose && !nativeSeen && nativeLoaded()) {
                    nativeSeen = true;
                    trace(start, "graphics/audio library mapped");
                }
                // Only sample other threads for explicit diagnostics, or
                // occasionally to locate a separate render thread.
                if ((diagnose && !modsSeen) || (i % 8 == 0 && !render.getName().equals("Render thread"))) {
                    for (var thread : Thread.getAllStackTraces().entrySet()) {
                        if (thread.getKey().getName().equals("Render thread")) render = thread.getKey();
                        if (!diagnose || modsSeen) continue;
                        for (var frame : thread.getValue()) {
                            if (!modInitialization(frame)) continue;
                            modsSeen = true;
                            trace(start, "mod initialization observed, nativeMapped=" + nativeLoaded());
                            break;
                        }
                    }
                }
                if (frameSeen) {
                    if (modsSeen) return;
                    continue;
                }
                if (!render.getName().equals("Render thread")) continue;
                for (var frame : render.getStackTrace()) {
                    if (presenting(frame)) {
                        Files.createFile(ipc.resolve("frame"));
                        if (!diagnose) return;
                        trace(start, "frame submission observed");
                        frameSeen = true;
                        if (modsSeen) return;
                        break;
                    }
                }
            }
        } catch (Exception ignored) { /* Optional telemetry never blocks the game. */ }
    }

    // Resolve only after observing the actual game loop. Loading Minecraft
    // through the system loader would bypass Knot / ModLauncher transforms.
    private static Object read(Object target, String... names) throws Exception {
        for (String name : names) {
            try {
                return target.getClass().getMethod(name).invoke(target);
            } catch (NoSuchMethodException absent) {
                try {
                    return target.getClass().getField(name).get(target);
                } catch (NoSuchFieldException ignored) {}
            }
        }
        throw new NoSuchMethodException(names[0]);
    }

    private static final class Menu {
        final Object game;
        final boolean intermediary;
        final Path ipc;
        final boolean warm;
        final boolean diagnose;
        final long start;
        final ProcessHandle parent;
        boolean hidden, ready;
        int consecutive;
        Class<?> api;
        long handle;
        boolean sdl;

        Menu(Object game, boolean intermediary, Path ipc, boolean warm, boolean diagnose, long start) {
            this.game = game;
            this.intermediary = intermediary;
            this.ipc = ipc;
            this.warm = warm;
            this.diagnose = diagnose;
            this.start = start;
            parent = ProcessHandle.of(Long.getLong("lemon.parent", -1L)).orElse(null);
        }

        void window(String action) throws Exception {
            String method = sdl ? "SDL_" + action + "Window" : "glfw" + action + "Window";
            Object result = api.getMethod(method, long.class).invoke(null, handle);
            if (Boolean.FALSE.equals(result)) throw new IllegalStateException(method);
        }

        void hide() throws Exception {
            Object window = read(game, "getWindow", "method_22683");
            handle = (long)read(window, "handle", "getWindow", "method_4490");
            if (handle == 0) throw new IllegalStateException("No game window");
            var loader = window.getClass().getClassLoader();
            try {
                window.getClass().getMethod("handle");
                api = Class.forName("org.lwjgl.sdl.SDLVideo", false, loader);
                sdl = true;
            } catch (NoSuchMethodException | ClassNotFoundException glfw) {
                api = Class.forName("org.lwjgl.glfw.GLFW", false, loader);
            }
            api.getMethod(sdl ? "SDL_ShowWindow" : "glfwShowWindow", long.class);
            window("Hide");
            hidden = true;
        }

        boolean show() throws Exception {
            if (hidden) {
                window("Show");
                hidden = false;
                try { window(sdl ? "Raise" : "Focus"); } catch (Exception ignored) {}
            }
            if (warm) Files.createFile(ipc.resolve("shown"));
            return true;
        }

        // Always invoked by the Minecraft executor, including window operations.
        boolean tick() throws Exception {
            try {
                if (warm && (Files.exists(ipc.resolve("show")) || parent == null || !parent.isAlive()
                        || !Files.isDirectory(ipc) || System.nanoTime() - start > 900_000_000_000L))
                    return show();
                Object screen, overlay;
                try {
                    screen = read(game, "screen", "field_1755");
                    overlay = read(game, "getOverlay", "method_18506");
                } catch (NoSuchMethodException modern) {
                    Object gui = read(game, "gui");
                    screen = read(gui, "screen");
                    overlay = read(gui, "overlay");
                }
                String name = screen == null ? "" : screen.getClass().getName();
                boolean title = name.equals(intermediary ? "net.minecraft.class_442"
                    : "net.minecraft.client.gui.screens.TitleScreen");
                // Don't conceal prompts, accessibility setup or mod error screens.
                if ((screen != null && !title && overlay == null) || (ready && (!title || overlay != null)))
                    return show();
                if (warm && !hidden) hide();
                consecutive = title && overlay == null ? consecutive + 1 : 0;
                if (!ready && consecutive >= 3) {
                    if (diagnose) trace(start, "C3 title screen without overlay, nativeMapped=" + nativeLoaded()
                        + ", disk checkpoint disabled");
                    if (!warm) return true;
                    Files.createFile(ipc.resolve("menu"));
                    ready = true;
                }
                if (!ready && System.nanoTime() - start > 300_000_000_000L) return show();
                return false;
            } catch (Throwable e) {
                trace(start, "menu control unavailable: " + e.getClass().getSimpleName());
                return show();
            }
        }
    }

    private static void monitorMenu(Path ipc, boolean warm, boolean diagnose, long start) {
        Menu menu = null;
        try {
            for (int i = 0; i < 1200 && menu == null; i++) {
                if (warm && Files.exists(ipc.resolve("show"))) return;
                Thread.sleep(250);
                for (var thread : Thread.getAllStackTraces().entrySet()) {
                    if (!thread.getKey().getName().equals("Render thread")) continue;
                    for (var frame : thread.getValue()) {
                        String cls = frame.getClassName();
                        boolean mapped = cls.equals("net.minecraft.class_310");
                        if (!(mapped && frame.getMethodName().equals("method_1514"))
                            && !(cls.equals("net.minecraft.client.Minecraft") && frame.getMethodName().equals("run")))
                            continue;
                        var mc = Class.forName(cls, false, thread.getKey().getContextClassLoader());
                        var instance = mc.getMethod(mapped ? "method_1551" : "getInstance").invoke(null);
                        menu = new Menu(instance, mapped, ipc, warm, diagnose, start);
                        break;
                    }
                    if (menu != null) break;
                }
            }
            if (menu == null) return;
            while (true) {
                var task = new java.util.concurrent.FutureTask<Boolean>(menu::tick);
                ((java.util.concurrent.Executor)menu.game).execute(task);
                if (task.get()) return;
                Thread.sleep(80);
            }
        } catch (Throwable e) {
            trace(start, "menu observer unavailable: " + e);
        } finally {
            if (warm && !Files.exists(ipc.resolve("shown"))) {
                try { Files.createFile(ipc.resolve("shown")); } catch (Exception ignored) {}
            }
        }
    }

    public static void main(String[] inputs) throws Exception {
        var bridge = new LemonBridge(inputs[0]);
        Core.getGlobalContext().register(bridge);
        // Warp replaces java.class.path on restore. Passing a full modded -cp
        // to the restore JVM can overflow its fixed-size property buffer.
        String classPath = System.getProperty("java.class.path");
        if (classPath == null || classPath.isBlank()) throw new IllegalStateException("Missing class path");
        try {
            Core.checkpointRestore();
        } catch (jdk.crac.CheckpointException failure) {
            for (Throwable reason : failure.getSuppressed()) {
                if (reason.getClass().getSimpleName().equals("CheckpointOpenFileException")) {
                    failure.printStackTrace();
                    System.exit(75); // Ask Rust for one fresh training process.
                }
            }
            throw failure;
        }
        if (!bridge.restored || Thread.currentThread() != bridge.owner)
            throw new IllegalStateException("Invalid restore");
        System.setProperty("java.class.path", classPath);
        var method = bridge.entry.getMethod("main", String[].class);
        var ipc = Path.of(System.getProperty("lemon.ipc"));
        Files.createFile(ipc.resolve("ready"));
        var in = new DataInputStream(System.in);
        int count = in.readInt();
        if (count == -1) {
            // BootstrapLauncher discovers ModLauncher from this property.
            if (!classPath.equals(System.getProperty("java.class.path")))
                throw new IllegalStateException("Class path changed during restore");
            return;
        }
        String[] args = new String[count];
        for (int i = 0; i < args.length; i++) {
            byte[] bytes = new byte[in.readInt()];
            in.readFully(bytes);
            args[i] = new String(bytes, StandardCharsets.UTF_8);
        }
        boolean diagnose = in.readBoolean();
        boolean warm = in.readBoolean();
        if (warm || diagnose) {
            long start = System.nanoTime();
            Thread.ofPlatform().daemon().name("Lemon Menu").start(() -> monitorMenu(ipc, warm, diagnose, start));
        }
        Thread.ofPlatform().daemon().name("Lemon Bridge").start(() -> bridge.observe(ipc, diagnose));
        try {
            method.invoke(null, (Object)args);
        } catch (InvocationTargetException e) {
            throw new RuntimeException("Loader failed", e.getCause());
        }
    }
}
