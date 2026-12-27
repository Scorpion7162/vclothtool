# Offline Windows test

This kit checks both vClothTool downloads in a disposable Windows Sandbox. Use an x64 Windows PC with Windows Sandbox enabled and working. Both builds are unsigned. Use a trusted copy and compare the ZIP hash with the release checksum before running it.

1. Extract the entire ZIP to a local folder. Close other Sandbox sessions.
2. Open PowerShell in the extracted folder and run `& .\test-sandbox.ps1`. The host verifies both builds, prepares a local configuration and prints the result file location. Use `& .\test-sandbox.ps1 -GenerateOnly` to check the files and prepare the configuration without starting a guest. If your PC restricts unsigned scripts, use a test host where running these reviewed local scripts is permitted.
3. Wait for the report. A successful guest run returns `passed = True` with the expected version and both hashes. Keep the printed `result.json` as evidence. A generated configuration alone does not prove that the guest ran.
4. Close the guest to discard its installation. The host keeps a temporary staging folder with the prepared files and report.

The guest has networking and clipboard sharing disabled. It receives read-only copies of the inputs and one writable result folder. It checks the portable app in a directory containing only its EXE before setup runs, then tests the installed app, shortcuts, project associations, MCP start-up, clean exit and uninstall. It also verifies that uninstall leaves an unrelated file intact.

Run the host script on each test PC. The generated configuration contains machine-specific paths. The guest script is for Windows Sandbox only. These checks do not measure graphics performance or run a FiveM server.
