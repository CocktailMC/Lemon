package lemon.probe;

import java.util.ArrayList;
import java.util.UUID;
import java.util.jar.JarFile;
import jdk.crac.Core;

// Run in a disposable directory. Never initialize game classes, open a window
// or supply game credentials. Keep actual Class objects live across restore.
public final class CracProbe {
    @SuppressWarnings("deprecation")
    public static void main(String[] args) throws Exception {
        var loader = CracProbe.class.getClassLoader();
        var classes = new ArrayList<Class<?>>();
        var main = Class.forName(args[1], false, loader);
        try (var jar = new JarFile(args[0])) {
            var files = jar.entries();
            while (files.hasMoreElements() && classes.size() < 2000) {
                String file = files.nextElement().getName();
                if (!file.endsWith(".class") || file.contains("-")) continue;
                String name = file.substring(0, file.length() - 6).replace('/', '.');
                classes.add(Class.forName(name, false, loader));
            }
        }
        if (classes.size() != 2000) throw new IllegalStateException("Not enough classes");
        var marker = UUID.randomUUID();
        System.out.println("loaded " + marker);
        if (args[2].equals("checkpoint")) Core.checkpointRestore();
        if (main != Class.forName(args[1], false, loader))
            throw new AssertionError("Client main class changed");
        for (var klass : classes) {
            if (klass != Class.forName(klass.getName(), false, loader))
                throw new AssertionError(klass.getName());
        }
        // Resolving a cached Class alone would not detect a broken JAR handle.
        try (var stream = loader.getResourceAsStream(args[1].replace('.', '/') + ".class")) {
            if (stream == null || stream.read() != 0xca)
                throw new AssertionError("Client JAR unavailable after restore");
        }
        System.out.println("ready " + marker + " " + System.getProperty("lemon.round"));
    }
}
