#!/usr/bin/env python3
"""Experimental Linux -> macOS NativeAOT + Rust builder and linker driver."""
import argparse
import json
import os
import platform
from pathlib import Path
import shlex
import shutil
import struct
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
BRIDGE = Path(__file__).with_name('macos-cross.proj')
SWIFT = 'swiftCoreFoundation swiftDarwin swiftDispatch swiftIOKit swiftObjectiveC swiftXPC swift_Builtin_float swift_errno swift_math swift_signal swift_stdio swift_time swiftsys_time swiftunistd'.split()


def run(args, **kwargs):
    print('+', shlex.join(map(str, args)), flush=True)
    subprocess.run(list(map(str, args)), check=True, **kwargs)


def task(config, target, **properties):
    run([config['dotnet'], 'msbuild', BRIDGE, '-nologo', '-t:' + target,
         '-p:TasksAssembly=' + config['tasks']] +
        ['-p:' + k + '=' + str(v) for k, v in properties.items()])


def link(config_path, args):
    c = json.loads(Path(config_path).read_text())
    native = Path(c['native'])
    # Rust sometimes supplies a response file. Zig accepts it; -o is normally
    # outside it, but expand for reliable output discovery and argument filtering.
    expanded = []
    for arg in args:
        expanded.extend(shlex.split(Path(arg[1:]).read_text()) if arg.startswith('@') else [arg])
    output = expanded[expanded.index('-o') + 1]
    # rustc's Apple clang framing chooses the architecture via -arch. The Zig
    # target below already chooses it. SDK discovery is handled explicitly.
    filtered = []
    i = 0
    while i < len(expanded):
        arg = expanded[i]
        if arg in ('-arch', '-isysroot'):
            i += 2
            continue
        if arg.startswith(('--target=', '-mmacosx-version-min=')):
            i += 1
            continue
        if arg in ('-Wl,-ld_classic', '-ld_classic'):
            i += 1
            continue
        filtered.append(arg)
        i += 1
    cmd = [c['zig'], 'cc', '--target=' + c['triple'], '-fno-sanitize=undefined']
    sdk = Path(c['sysroot'])
    cmd += ['-F' + str(sdk / 'System/Library/Frameworks'), '-L' + str(sdk / 'usr/lib'), '-L' + str(sdk / 'usr/lib/swift')]
    if (sdk / 'usr/include').is_dir():
        cmd += ['-isysroot', str(sdk)]
    cmd += ['-L' + str(BRIDGE.parent)]
    cmd += filtered
    cmd += [native / 'WindBot.aotanywhere-managedcode-start.o', native / 'WindBot.o', native / 'WindBot.o.aotanywhere-managedcode-end.o', native / 'windbot-gs-pad.o']
    manifest = (native / 'native-dependencies.txt').read_text().splitlines()
    for dep in manifest:
        dep = dep.strip()
        if dep.startswith('runtime/'):
            p = (native / dep).resolve()
            if not p.is_relative_to(native.resolve()):
                raise ValueError('Invalid native dependency path')
            cmd.append(p)
        elif dep.startswith('-framework '):
            cmd += ['-framework', dep.split(' ', 1)[1]]
        elif dep.startswith('-l'):
            cmd.append(dep)
        elif dep:
            raise ValueError('Unsupported dependency: ' + dep)
    if '-lswiftCore' in manifest:
        cmd += ['-Wl,-dead_strip_dylibs'] + ['-l' + x for x in SWIFT]
    run(cmd)
    # Called only after a fresh successful link, never on an incremental skip.
    task(c, 'PatchExecutable', BinaryFile=output)


def preserve_unbox_section(path):
    # AotAnywhere 1.2.1 predates its upstream __unbox fix: Zig otherwise folds
    # these stubs into managed code, whose EH/GC tables do not describe them.
    # Patch only the extracted Zig input, never the redistributable archive.
    data = bytearray(path.read_bytes())
    if len(data) < 32 or struct.unpack_from('<I', data)[0] != 0xfeedfacf:
        raise ValueError('Expected a little-endian 64-bit Mach-O ILC object')
    if struct.unpack_from('<I', data, 12)[0] != 1:
        raise ValueError('Expected a relocatable Mach-O object')
    commands, command_bytes = struct.unpack_from('<II', data, 16)
    command_end = 32 + command_bytes
    if command_end > len(data):
        raise ValueError('Invalid Mach-O command table')
    offset = 32
    found = 0
    for _ in range(commands):
        if offset + 8 > command_end:
            raise ValueError('Truncated Mach-O command')
        command, size = struct.unpack_from('<II', data, offset)
        if size < 8 or offset + size > command_end:
            raise ValueError('Invalid Mach-O load command')
        if command == 0x19:
            if size < 72:
                raise ValueError('Truncated Mach-O segment')
            sections = struct.unpack_from('<I', data, offset + 64)[0]
            if 72 + sections * 80 > size:
                raise ValueError('Invalid Mach-O segment section table')
            for i in range(sections):
                section = offset + 72 + i * 80
                name = bytes(data[section:section + 16]).split(b'\0')[0]
                segment = bytes(data[section + 16:section + 32]).split(b'\0')[0]
                if name == b'__unbox' and segment == b'__TEXT':
                    flags = struct.unpack_from('<I', data, section + 64)[0]
                    struct.pack_into('<I', data, section + 64, flags & ~0x80000400)
                    found += 1
        offset += size
    if found != 1:
        raise ValueError('Expected NativeAOT __unbox section is missing')
    path.write_bytes(data)


def build():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('arch', choices=['x64', 'arm64'])
    parser.add_argument('--output', default=str(ROOT / 'artifacts'))
    opts = parser.parse_args()
    out = Path(opts.output).resolve()
    rid = 'osx-' + opts.arch
    rust_target = ('x86_64' if opts.arch == 'x64' else 'aarch64') + '-apple-darwin'
    triple = ('x86_64' if opts.arch == 'x64' else 'aarch64') + '-macos.13.0'
    native = out / 'native' / rid
    native.mkdir(parents=True, exist_ok=True)
    dotnet = shutil.which('dotnet')
    ar = shutil.which('llvm-ar')
    if not dotnet or not ar:
        parser.error('Install .NET 10 SDK, Rust (rustup), Python 3 and llvm-ar first')
    run(['rustup', 'target', 'add', rust_target])
    run([dotnet, 'publish', ROOT / 'WindBot.csproj', '-c', 'Release', '-r', rid,
         '-p:NativeLib=Static', '-p:WindBotMacCross=true', '-p:CppLibCreator=' + ar,
         '-p:StripSymbols=false', '--artifacts-path', out / 'dotnet' / rid, '-o', native])
    packages = Path(os.environ.get('NUGET_PACKAGES', str(Path.home() / '.nuget/packages')))
    package = packages / 'studev.aotanywhere/1.2.1/build'
    tasks = package / 'tasks/AotAnywhere.Tasks.dll'
    host_arch = {'aarch64': 'arm64', 'x86_64': 'x64'}.get(platform.machine())
    if not host_arch or sys.platform != 'linux':
        parser.error('This experimental driver requires Linux x64 or arm64')
    zig = os.environ.get('WINDBOT_ZIG', str(packages / ('vezel.zig.toolsets.linux-' + host_arch) / '0.17.1.1/tools/zig'))
    if not Path(zig).is_file() or not tasks.is_file():
        parser.error('Restored AotAnywhere toolchain/tasks are missing')
    version = subprocess.check_output([zig, 'version'], text=True).strip()
    if version != '0.17.1':
        parser.error('This link bridge requires Zig 0.17.1, got ' + version)
    c = dict(dotnet=dotnet, zig=zig, tasks=str(tasks), native=str(native), triple=triple,
             sysroot=os.environ.get('AOTANYWHERE_APPLE_SYSROOT', str(package / 'apple-sysroot')))
    # Extract the SDK-generated ILC object, preserving its basename for Zig.
    members = subprocess.check_output([ar, 't', native / 'WindBot.a'], text=True).splitlines()
    if members != ['WindBot.o']:
        raise RuntimeError('Unexpected NativeAOT archive members: ' + repr(members))
    run([ar, 'x', native / 'WindBot.a'], cwd=native)
    if not (native / 'WindBot.o').is_file():
        raise RuntimeError('Static archive did not contain WindBot.o')
    # Leave WindBot.a unchanged for ordinary Apple-toolchain consumers. Only
    # the extracted object used by the Zig linker gets Zig-specific fixups.
    task(c, 'PrepareObject', ObjectFile=native / 'WindBot.o')
    preserve_unbox_section(native / 'WindBot.o')
    for source, filename in [('aotanywhere-managedcode-start.s', 'WindBot.aotanywhere-managedcode-start.o'),
                             ('aotanywhere-managedcode-end.s', 'WindBot.o.aotanywhere-managedcode-end.o'),
                             ('aotanywhere-gs-pad.c', 'windbot-gs-pad.o')]:
        input_source = package / source
        if source == 'aotanywhere-managedcode-start.s':
            # 1.2.1 pins __unbox bounds to an empty range. With the section
            # preserved above, let Zig synthesize its actual bounds instead.
            input_source = native / 'windbot-managedcode-start.s'
            input_source.write_text('.section __TEXT,__managedcode,regular,pure_instructions\n.globl "section$start$__TEXT$__managedcode"\n"section$start$__TEXT$__managedcode":\n')
        run([zig, 'cc', '--target=' + triple, '-fno-sanitize=undefined', '-c', input_source, '-o', native / filename])
    (native / 'native-rid.txt').write_text(rid + '\n')
    config = out / (rid + '-link.json')
    config.write_text(json.dumps(c))
    wrapper = out / (rid + '-linker')
    wrapper.write_text('#!/bin/sh\nexec ' + shlex.join([sys.executable, str(Path(__file__).resolve()), '--link', str(config)]) + ' "$@"\n')
    wrapper.chmod(0o755)
    env = os.environ.copy()
    env.update(WINDBOT_MACOS_CROSS='1', WINDBOT_NATIVE_DIR=str(native), WINDBOT_MACOS_LINK_CONFIG=str(config), CARGO_TARGET_DIR=str(out / 'cargo'), MACOSX_DEPLOYMENT_TARGET='13.0')
    env['CARGO_TARGET_' + rust_target.upper().replace('-', '_') + '_LINKER'] = str(wrapper)
    # libsqlite3-sys builds bundled C sources; its compiler must target macOS
    # too, but must not run the NativeAOT final-link wrapper.
    cc_wrapper = out / (rid + '-cc')
    cc_args = [zig, 'cc', '--target=' + triple, '-fno-sanitize=undefined']
    sdk = Path(c['sysroot'])
    if (sdk / 'usr/include').is_dir():
        cc_args += ['-isysroot', str(sdk)]
    cc_wrapper.write_text('#!/bin/sh\nexec ' + shlex.join([sys.executable, str(Path(__file__).resolve()), '--cc', json.dumps(cc_args)]) + ' "$@"\n')
    cc_wrapper.chmod(0o755)
    env['CC_' + rust_target.replace('-', '_')] = str(cc_wrapper)
    env['AR_' + rust_target.replace('-', '_')] = ar
    run(['cargo', 'build', '--release', '--target', rust_target, '--bin', 'winbot', '--example', 'list'], cwd=ROOT, env=env)
    executable = out / 'executable' / rid
    executable.mkdir(parents=True, exist_ok=True)
    shutil.copy2(out / 'cargo' / rust_target / 'release/winbot', executable / 'windbot')
    packages_out = out / 'packages'
    packages_out.mkdir(exist_ok=True)
    run(['tar', '-czf', packages_out / ('windbot-' + rid + '.tar.gz'), '-C', executable, 'windbot'])
    shutil.make_archive(str(packages_out / ('windbot-' + rid + '-static')), 'zip', native)


if __name__ == '__main__':
    if sys.argv[1:2] == ['--cc']:
        run(json.loads(sys.argv[2]) + [x for x in sys.argv[3:] if not x.startswith(('--target=', '-mmacosx-version-min='))])
    elif sys.argv[1:2] == ['--link']:
        link(sys.argv[2], sys.argv[3:])
    else:
        build()
