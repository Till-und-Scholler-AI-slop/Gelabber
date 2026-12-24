// usage: secret.exe put NAME | secret.exe has NAME : a password in the Credential Manager. `has` ends with 0 when it is there.
#include <windows.h>
#include <wincred.h>
int main(int n, char **a) {
    if (n != 3) return 2;
    CREDENTIALA *c;
    if (a[1][0] == 'h') return !CredReadA(a[2], CRED_TYPE_GENERIC, 0, &c);
    return !CredWriteA(&(CREDENTIALA){.Type = CRED_TYPE_GENERIC, .TargetName = a[2], .CredentialBlobSize = 3, .CredentialBlob = (BYTE *)"abc", .Persist = CRED_PERSIST_LOCAL_MACHINE}, 0);
}
