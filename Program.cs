using System;
using System.IO;
using System.Threading;
using System.Diagnostics;
using WindBot.Game;

namespace WindBot
{
    internal static class Program
    {
        private static int _randomSeed = Environment.TickCount;
        [ThreadStatic]
        private static Random _seededRandom;
        internal static Random Rand => _seededRandom ?? Random.Shared;
        internal static bool ServerMode;

        internal static int RunBot(WindBotInfo info)
        {
            GameClient client = null;
            // All errors should be caught instead of causing the program to crash.
            try
            {
                _seededRandom = new Random(info.Seed != 0 ? info.Seed : Interlocked.Increment(ref _randomSeed));
                client = new GameClient(info);
                Logger.SetContext(client.GetLogContext);
                client.Start();
                Logger.DebugWriteLine(client.Username + " started.");
                while (client.Connection.IsConnected)
                {
                    try
                    {
                        client.Tick();
                        #if DEBUG
                            Thread.Sleep(1);
                        #else
                            Thread.Sleep(30);
                        #endif
                    }
                    catch (Exception ex)
                    {
                        if (Debugger.IsAttached)
                            throw;
                        client?.Log?.Event("error", new LogRecord { ["code"] = "Tick", ["detail"] = ex.ToString() });
                        client?.Log?.AbortRequest();
                        Logger.WriteErrorLine("Tick Error", ex);
                    }
                }
                Logger.DebugWriteLine(client.Username + " end.");
                return 0;
            }
            catch (Exception ex)
            {
                if (Debugger.IsAttached)
                    throw;
                client?.Log?.Event("error", new LogRecord { ["code"] = "Run", ["detail"] = ex.ToString() });
                Logger.WriteErrorLine("Run Error", ex);
                return 1;
            }
            finally
            {
                try
                {
                    client?.Behavior?.FinishDuel("disconnect");
                }
                finally
                {
                    _seededRandom = null;
                    info.LogEntry?.FailIfPending();
                    Logger.ClearContext();
                }
            }
        }

        public static FileStream ReadFile(string directory, string filename, string extension)
        {
            string tryfilename = filename + "." + extension;
            string fullpath = Path.Combine(directory, tryfilename);
            if (!File.Exists(fullpath))
                fullpath = filename;
            if (!File.Exists(fullpath))
                fullpath = Path.Combine("../", filename);
            if (!File.Exists(fullpath))
                fullpath = Path.Combine("../deck/", filename);
            if (!File.Exists(fullpath))
                fullpath = Path.Combine("../", tryfilename);
            if (!File.Exists(fullpath))
                fullpath = Path.Combine("../deck/", tryfilename);
            return new FileStream(fullpath, FileMode.Open, FileAccess.Read);
        }
    }
}