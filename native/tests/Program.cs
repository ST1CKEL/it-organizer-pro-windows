if (args.Length == 2 && args[0] == "--data-dir" && Environment.GetEnvironmentVariable("ITOP_TEST_PROTOCOL_FAILURE") == "1")
{
    await Organizer.ProtocolTests.FaultBackend(args[1]);
    return;
}
if (args.Length == 2 && args[0] == "--large-rpc-fixture")
{
    Console.WriteLine(Organizer.Json.Write(Organizer.ProtocolTests.CreateLargeFixture(args[1])));
    return;
}
if (args.Length == 2 && args[0] == "--search-benchmark-fixture")
{
    Organizer.ProtocolTests.CreateSearchFixture(args[1]);
    return;
}
await Organizer.SelfTests.Run();

await Organizer.WorkspaceFeatureTests.Run();
await Organizer.ServerImportTests.Run();
await Organizer.SystemLockTests.Run();

await Organizer.ProtocolTests.Run();
