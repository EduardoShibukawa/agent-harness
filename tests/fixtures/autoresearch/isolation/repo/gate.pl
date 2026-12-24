# Isolation fixture gate (AH-I011-S04): `perl gate.pl <step>`, one step per gate
# so the ledger names the one that failed. Perl because macOS ships it and a
# version-manager shim would break under the test's fake HOME.
use strict;
use warnings;
use Errno qw(EACCES EPERM);
use IO::Socket::INET;
use Time::HiRes qw(time);

$SIG{ALRM} = sub { die "step timed out\n" };

# Seatbelt refuses with EPERM; "not found" or "unreachable" would prove nothing.
sub refused { return $! == EPERM || $! == EACCES }

sub must_not_read {
    my ($path) = @_;
    die "$path was read\n" if open(my $f, '<', $path);
    die "$path: $!\n" unless refused();
}

my %steps = (
    env => sub {
        for my $name (qw(HKIT_FIXTURE_TOKEN GITHUB_TOKEN)) {
            die "$name is visible\n" if exists $ENV{$name};
        }
        die "passthrough was dropped\n" unless ($ENV{HKIT_FIXTURE_PASS} // '') eq 'kept';
    },
    loopback => sub {
        alarm 5;
        my $server = IO::Socket::INET->new(LocalAddr => '127.0.0.1', LocalPort => 0, Listen => 1)
            or die "listen: $!\n";
        my $pid = fork() // die "fork: $!\n";
        if (!$pid) {
            my $client = $server->accept or exit 1;
            <$client>;
            print $client "HTTP/1.0 200 OK\r\n\r\nok\n";
            exit 0;
        }
        my $c = IO::Socket::INET->new(PeerAddr => '127.0.0.1', PeerPort => $server->sockport)
            or die "connect: $!\n";
        print $c "GET / HTTP/1.0\r\n\r\n";
        my $status = <$c> // '';
        die "no HTTP answer\n" unless $status =~ /200 OK/;
    },
    # 192.0.2.1 is TEST-NET, never routed: only a sandbox refuses it at once.
    outbound => sub {
        my $t0 = time;
        alarm 2;
        die "connected\n" if IO::Socket::INET->new(PeerAddr => '192.0.2.1', PeerPort => 80);
        die "connect: $!\n" unless refused();
        die "refused too late\n" if time - $t0 >= 2;
    },
    credentials => sub {
        open(my $f, '<', "$ENV{HOME}/readable") or die "HOME is not readable: $!\n";
        must_not_read("$ENV{HOME}/.ssh/id_ed25519");
        must_not_read("$ENV{HOME}/.config/gh/hosts.yml");
        # A renamed parent would take the file out of its rule.
        die ".config was renamed\n" if rename("$ENV{HOME}/.config", "$ENV{HOME}/moved");
        die "rename: $!\n" unless refused();
    },
    bind => sub {
        die "bound every interface\n"
            if IO::Socket::INET->new(LocalAddr => '0.0.0.0', LocalPort => 0, Listen => 1);
        die "bind: $!\n" unless refused();
    },
    dns => sub {
        die "a name was resolved\n" if gethostbyname('example.com');
    },
);

my $step = $steps{ $ARGV[0] // '' } or die "unknown step\n";
$step->();
