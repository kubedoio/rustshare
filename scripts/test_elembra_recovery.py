#!/usr/bin/env python3
"""Exercise supported recovery using realistic Docker and Compose ID formats."""
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


DOCKER = '''#!/usr/bin/env python3
import os,sys
from pathlib import Path
args=sys.argv[1:]; root=Path(os.environ['FIXTURE']); stopped=root/'stopped'
container='a'*64; image='sha256:'+'c'*64
if args[0]=='ps':
    if not stopped.exists() or '-aq' in args or '-a' in args:
        print(container if '--no-trunc' in args else container[:12])
elif args[:2]==['image','inspect']:
    print('sha256:'+'d'*64 if os.environ.get('CHANGED_IMAGE') else image)
elif args[0]=='inspect':
    form=args[args.index('--format')+1]
    if 'Config.Labels' in form: print(f'fixture {root} {root}/compose.yml')
    elif '.Image' in form: print(image)
    elif '.State.Running' in form: print('false' if stopped.exists() else 'true')
    else: raise SystemExit(90)
elif args[0]=='compose':
    if 'ps' in args: print(container)
    elif 'images' in args: print(image.removeprefix('sha256:')[:12])
    elif 'config' in args: print('stable configuration')
    elif 'stop' in args: stopped.touch()
    elif 'start' in args: stopped.unlink(missing_ok=True)
    elif 'run' in args: (root/'recovered').write_text(sys.stdin.read())
    else: raise SystemExit(91)
else: raise SystemExit(92)
'''


class RecoveryTests(unittest.TestCase):
    def test_exact_container_and_image_identity_is_preserved(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in ['scripts', 'config', 'bin']:
                (root / name).mkdir()
            shutil.copy(Path(__file__).with_name('elembra.sh'), root / 'scripts/elembra.sh')
            (root / 'scripts/docker-project-safety.sh').write_text('')
            (root / 'config/buzz-compatibility.env').write_text('')
            (root / 'compose.yml').write_text('services: {}')
            (root / '.env').write_text('ELEMBRA_CORE_ONLY=true\n')
            password = root / 'password'
            password.write_text('synthetic-recovery-password\n')
            password.chmod(0o600)
            (root / 'bin/docker').write_text(DOCKER)
            (root / 'bin/docker').chmod(0o755)
            env = dict(os.environ, PATH=str(root / 'bin') + ':' + os.environ['PATH'], FIXTURE=str(root))
            command = ['bash', str(root / 'scripts/elembra.sh'), 'admin-recover-sole-enabled', str(password)]
            subprocess.run(command, env=env, check=True, capture_output=True)
            self.assertEqual((root / 'recovered').read_text(), password.read_text())
            self.assertFalse((root / 'stopped').exists())
            (root / 'recovered').unlink()
            rejected = subprocess.run(command, env=dict(env, CHANGED_IMAGE='true'), capture_output=True)
            self.assertNotEqual(rejected.returncode, 0)
            self.assertFalse((root / 'recovered').exists())


if __name__ == '__main__':
    unittest.main()
