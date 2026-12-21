const { spawnSync } = require("node:child_process");

module.exports = (name) => {
  const system = `${process.platform}-${process.arch}`;
  const file = process.platform === "win32" ? `${name}.exe` : name;
  let program;
  try {
    program = require.resolve(`oximd-${system}/bin/${file}`);
  } catch {
    console.error(
      `The package oximd-${system} is missing: npm left out the optional packages, or there is no program for this system.`,
    );
    process.exit(1);
  }
  const { status, error } = spawnSync(program, process.argv.slice(2), { stdio: "inherit" });
  if (error) throw error;
  process.exit(status ?? 1);
};
