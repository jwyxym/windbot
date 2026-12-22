using System;
using System.IO;
using System.Threading;
using System.Diagnostics;
using WindBot.Game;

namespace WindBot
{
    internal static class Program
    {
        [ThreadStatic]
        private static Random _seededRandom;
        internal static Random Rand => _seededRandom ?? Random.Shared;
        internal static bool ServerMode;

        internal static int RunBot(WindBotInfo info)
        {
            // All errors should be caught instead of causing the program to crash.
            try
            {
                if (info.Seed != 0)
                    _seededRandom = new Random(info.Seed);
                GameClient client = new GameClient(info);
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
                Logger.WriteErrorLine("Run Error", ex);
                return 1;
            }
            finally
            {
                _seededRandom = null;
                Logger.ClearContext();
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