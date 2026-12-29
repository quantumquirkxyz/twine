//! Binary entry point for twine: a demonstration of the library API.
use twine::Account;
use twine::BankAccount;

fn main() {
    let mut savings = BankAccount::new("ACC-1001", "Ada Lovelace", 500.00);
    let mut checking = BankAccount::new("ACC-2002", "Alan Turing", 150.00);
    let _ = savings.deposit(250.00);
    let _ = checking.withdraw(75.00);
    println!("{}: {:.2}", savings.holder_name, savings.balance());
    println!("{}: {:.2}", checking.holder_name, checking.balance());
}
