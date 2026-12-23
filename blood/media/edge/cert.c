/* A self-signed certificate as `serverCertificateHashes` demands it: ECDSA P-256, valid for less
 * than 14 days. */
#include <openssl/bn.h>
#include <openssl/ec.h>
#include <openssl/evp.h>
#include <openssl/pem.h>
#include <openssl/x509v3.h>
#include <stdint.h>
#include <string.h>

static int add(X509 *x, int nid, const char *value) {
    X509V3_CTX c;
    X509V3_set_ctx_nodb(&c);
    X509V3_set_ctx(&c, x, x, NULL, NULL, 0);
    X509_EXTENSION *e = X509V3_EXT_conf_nid(NULL, &c, nid, value);
    int ok = e && X509_add_ext(x, e, -1);
    X509_EXTENSION_free(e);
    return ok;
}

static int copy(BIO *from, uint8_t *to, uint32_t cap, uint32_t *len) {
    char *data = NULL;
    long n = BIO_get_mem_data(from, &data);
    if (n <= 0 || (uint32_t)n > cap) return 0;
    memcpy(to, data, (size_t)n);
    *len = (uint32_t)n;
    return 1;
}

/* Answers 0, or -1 when OpenSSL failed or a buffer was too small. */
int32_t gab_cert_new(const char *name, int64_t from_s, int64_t until_s, uint8_t *cert, uint32_t cert_cap, uint32_t *cert_len,
                     uint8_t *key, uint32_t key_cap, uint32_t *key_len, uint8_t *sha256) {
    int ok = 0;
    char san[256];
    EVP_PKEY *k = EVP_EC_gen("P-256");
    X509 *x = X509_new();
    BIGNUM *serial = BN_new();
    BIO *c = BIO_new(BIO_s_mem()), *p = BIO_new(BIO_s_mem());
    unsigned int n = 0;
    if (!k || !x || !serial || !c || !p || strlen(name) > 200) goto out;
    if (!X509_set_version(x, X509_VERSION_3) || !BN_rand(serial, 120, BN_RAND_TOP_ONE, BN_RAND_BOTTOM_ANY)) goto out;
    if (!BN_to_ASN1_INTEGER(serial, X509_get_serialNumber(x))) goto out;
    if (!ASN1_TIME_set(X509_getm_notBefore(x), (time_t)from_s) || !ASN1_TIME_set(X509_getm_notAfter(x), (time_t)until_s)) goto out;
    X509_NAME *subject = X509_get_subject_name(x);
    if (!X509_NAME_add_entry_by_txt(subject, "CN", MBSTRING_ASC, (const unsigned char *)name, -1, -1, 0)) goto out;
    if (!X509_set_issuer_name(x, subject) || !X509_set_pubkey(x, k)) goto out;
    strcpy(san, "DNS:");
    strcat(san, name);
    /* A client trusts two of these at once. Both have the same name, so only the key ids tell which one signed. */
    if (!add(x, NID_subject_key_identifier, "hash") || !add(x, NID_authority_key_identifier, "keyid:always")) goto out;
    if (!add(x, NID_subject_alt_name, san) || !X509_sign(x, k, EVP_sha256()) || !X509_digest(x, EVP_sha256(), sha256, &n) || n != 32) goto out;
    ok = PEM_write_bio_X509(c, x) && PEM_write_bio_PrivateKey(p, k, NULL, NULL, 0, NULL, NULL) && copy(c, cert, cert_cap, cert_len) &&
         copy(p, key, key_cap, key_len);
out:
    BIO_free(c);
    BIO_free(p);
    BN_free(serial);
    X509_free(x);
    EVP_PKEY_free(k);
    return ok ? 0 : -1;
}
