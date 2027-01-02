// Mojang's generic Linux classifier contains x86-64 binaries. Keep the
// original version manifest intact and resolve the same path at launch.
use super::*;

pub(crate) fn artifact(lib: &Value, arch: &str) -> Result<Option<Value>> {
    if arch != "aarch64" {
        return Ok(None);
    }
    let Some(name) = lib["name"]
        .as_str()
        .and_then(|s| s.strip_prefix("org.lwjgl:"))
        .and_then(|s| s.strip_suffix(":natives-linux"))
    else {
        return Ok(None);
    };
    // Maven Central SHA-1 and byte length for each natives-linux-arm64 JAR.
    let mut fields = include_str!("lwjgl-arm64.txt")
        .lines()
        .map(str::split_ascii_whitespace)
        .find(|row| row.clone().next() == Some(name))
        .with_context(|| format!("暂无匹配的 ARM64 原生库 {name}，请尝试 Minecraft 1.21.1"))?;
    let path = crate::game::maven_path(&format!("org.lwjgl:{name}:natives-linux-arm64"))?;
    let sha = fields.nth(1).context("缺少 ARM64 校验值")?;
    let size = fields
        .next()
        .context("缺少 ARM64 文件大小")?
        .parse::<u64>()?;
    Ok(Some(json!({"path":path,"sha1":sha,"size":size,
        "url":format!("https://repo.maven.apache.org/maven2/{path}")})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arm64_lwjgl() -> Result<()> {
        let lib = json!({"name":"org.lwjgl:lwjgl-glfw:3.3.3:natives-linux"});
        assert!(artifact(&lib, "x86_64")?.is_none());
        let arm = artifact(&lib, "aarch64")?.unwrap();
        assert_eq!(
            arm["path"],
            "org/lwjgl/lwjgl-glfw/3.3.3/lwjgl-glfw-3.3.3-natives-linux-arm64.jar"
        );
        assert!(artifact(&json!({"name":"org.lwjgl:lwjgl:3.3.3"}), "aarch64")?.is_none());
        assert!(
            artifact(
                &json!({"name":"org.lwjgl:lwjgl:0:natives-linux"}),
                "aarch64"
            )
            .is_err()
        );
        Ok(())
    }
}
